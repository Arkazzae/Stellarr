//! Where the reader is in a channel, as on the web transcript: the unread
//! line (`transcriptRows.ts`, `unread.ts`), the way back down
//! (`useArrivals.ts`), jumps to a message (`useJumpTo.ts`) and the page
//! before the oldest message (`useOlderHistory.ts`).
use super::*;
use stellarr_client::chat_ops::ResultView;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::text::{Face, centred};

/// Within this distance of the end the reader counts as reading the latest:
/// new messages are followed and the way back down is not offered.
const AT_BOTTOM: i64 = 48;
/// Older history is asked for once the top is this close.
const OLDER_MARGIN: u64 = 900;
/// Older pages one jump may load before the reader is asked to pick again.
pub(super) const JUMP_PAGES: u8 = 5;
/// The wash on a jump's target holds for 70 % of this, then fades out.
const FLASH_MS: u64 = 1200;
/// Lookup tokens for older pages, apart from the panel's and the rail's.
const PAGE_TOKEN: u64 = 1 << 62;
/// The "Nowe wiadomości" line above the first unread block.
pub(super) const UNREAD_LINE: u32 = 32;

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
    start: Option<u64>,
    fade: u8,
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

/// The way back down's size: the named pill once something arrived below,
/// the round arrow before.
pub(crate) fn jump_size(missed: bool) -> (u32, u32) {
    if missed {
        (jump_face().width(web!("message.unread")) + 42, 30)
    } else {
        (34, 34)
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
/// the edge, under the day heading when the block also starts a day.
#[inline]
pub(super) fn unread_line(s: &mut Surface, msg: &Row, v: Rect, y: i32, pad: i32) {
    if let Some(meta) = msg.remote.as_deref().filter(|m| m.unread) {
        paint_unread_line(s, v, y + if meta.day_start { 40 } else { 0 }, pad)
    }
}
fn paint_unread_line(s: &mut Surface, v: Rect, y: i32, pad: i32) {
    let left = v.x + pad;
    let right = v.x + v.width as i32 - pad;
    let text = web!("message.unread").to_uppercase();
    let face = Face::new(11, 600).tracking(60);
    let start = left + 22;
    let end = start + face.width(&text) as i32 + 10;
    s.fill(Rect::new(left, y + 18, 12, 1), BRAND);
    view::label_face(s, start, y + 11, right, &text, face, LILAC);
    s.fill(
        Rect::new(end, y + 18, (right - end).max(0) as u32, 1),
        BRAND,
    );
}

/// `.tr-jump`: the named pill's 13/600.
fn jump_face() -> Face {
    Face::new(13, 600)
}

/// The rows of the block holding row `i`: its head and the rows grouped under it.
fn block(rows: &[Row], i: usize) -> std::ops::Range<usize> {
    let head = (0..=i).rev().find(|&j| !rows[j].grouped).unwrap_or(0);
    let end = (i + 1..rows.len())
        .find(|&j| !rows[j].grouped)
        .unwrap_or(rows.len());
    head..end
}

/// The last row that is not your own message still on its way.
fn newest(rows: &[Row]) -> Option<&Row> {
    rows.iter().rev().find(|row| !row.outgoing())
}

fn find(rows: &[Row], id: &str) -> Option<usize> {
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
        t.row_y(t.len()) - i64::from(self.geometry.viewport.height)
    }
    pub(super) fn at_bottom(&self) -> bool {
        self.below() <= AT_BOTTOM
    }
    /// The newest message the server has.
    pub(super) fn last_id(&self) -> Option<String> {
        let row = newest(&self.room().messages)?;
        Some(row.remote.as_ref()?.id.clone())
    }

    /// After a snapshot: stay at the end if the reader was within reach of it,
    /// otherwise note a new message for the way back down. Then place the
    /// unread line, keep a jump and its wash on their message and ask for
    /// older history if the top is near.
    pub(super) fn settle_reading(&mut self, last: Option<String>, near: bool) {
        fn id(row: &Row) -> Option<&str> {
            row.remote.as_ref().map(|m| m.id.as_str())
        }
        let room = &mut self.rooms[self.active];
        // Opening a channel is not an arrival, an older page leaves the newest
        // message where it was, and losing the newest message is not one either.
        if near {
            room.timeline.scroll_to_end();
        } else if let Some(last) = last.as_deref()
            && newest(&room.messages).and_then(id) != Some(last)
            && room.messages.iter().rev().any(|row| id(row) == Some(last))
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
        let (column, style) = (self.geometry.column(), self.appearance.style);
        for (i, on) in [(old, false), (target, true)] {
            if let Some(i) = i {
                let row = &mut room.messages[i];
                row.remote.as_mut().unwrap().unread = on;
                room.timeline.set_height(i, row.height(column, style));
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
        let v = self.geometry.viewport;
        let (w, h) = jump_size(l.reading.missed);
        Some(Rect::new(
            v.x + (v.width as i32 - w as i32) / 2,
            v.y + v.height as i32 - 10 - h as i32,
            w,
            h,
        ))
    }

    /// `r` is the arrow's place in this frame's control list, if it has one.
    pub(super) fn paint_latest(&self, s: &mut Surface, r: Option<Rect>) {
        let Some(r) = r else { return };
        self.paint_jump(
            s,
            r,
            self.live.as_ref().is_some_and(|l| l.reading.missed),
            self.focus.hovered == Some(Control::Latest),
            self.focus.focused == Some(Control::Latest),
        );
    }
    /// The way back down at `r` (`.tr-jump`), for a channel and for a
    /// conversation alike.
    pub(crate) fn paint_jump(
        &self,
        s: &mut Surface,
        r: Rect,
        missed: bool,
        lit: bool,
        focused: bool,
    ) {
        let round = r.height / 2;
        if missed {
            s.rounded(r, round, BRAND);
            if lit {
                s.rounded(r, round, Color::rgba(255, 255, 255, 25));
            }
            view::label_face(
                s,
                r.x + 14,
                r.y + centred(13, r.height),
                r.x + r.width as i32 - 28,
                web!("message.unread"),
                jump_face(),
                ON_BRAND,
            );
            icon(s, "caret", r.x + r.width as i32 - 21, r.y + 9, 13, ON_BRAND);
        } else {
            s.rounded(r, round, if lit { OVER } else { PANEL });
            s.border(r, round, 1, LINE);
            icon(
                s,
                "caret",
                r.x + 10,
                r.y + 10,
                15,
                if lit { INK } else { DIM },
            );
        }
        if focused {
            s.border(r, round, 1, LILAC)
        }
    }

    /// The way back down: to the end, where nothing is missed any more.
    pub(super) fn catch_up(&mut self) {
        self.rooms[self.active].timeline.scroll_to_end();
        if let Some(l) = &mut self.live {
            l.reading.missed = false;
        }
        self.focus.focused = Some(Control::Input);
    }

    /// A press on the line above a reply goes to the message it answers.
    pub(super) fn follow_reply(&mut self, i: usize) -> bool {
        let Some((x, y)) = self.pointer else {
            return false;
        };
        let row = &self.room().messages[i];
        let Some(id) = row
            .wire()
            .and_then(|m| m.reply_to.as_ref())
            .map(|q| q.id.clone())
        else {
            return false;
        };
        if row.grouped {
            return false;
        }
        let top = self.row_y(i) + row.head_top(self.appearance.style) as i32;
        let left = self.geometry.viewport.x + self.geometry.padding() + 14;
        if !(top..top + 23).contains(&y) || x < left {
            return false;
        }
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

    /// Centres the block holding this message and washes it in the accent.
    /// False when the message is not loaded. A panel over the transcript
    /// closes first; one docked beside it stays, as on the web.
    pub(super) fn reveal(&mut self, id: &str) -> bool {
        let Some(i) = find(&self.room().messages, id) else {
            return false;
        };
        if self.panel.open && !self.panel.docked(self.geometry.w) {
            self.close_channel_panel();
        }
        let view = i64::from(self.geometry.viewport.height);
        let style = self.appearance.style;
        let room = &mut self.rooms[self.active];
        let rows = block(&room.messages, i);
        let t = &mut room.timeline;
        let top = t.row_y(rows.start) + i64::from(room.messages[rows.start].day_inset(style));
        let height = t.row_y(rows.end) - top;
        t.scroll_to(t.offset().saturating_add_signed(top - (view - height) / 2));
        let head = room.messages[rows.start]
            .remote
            .as_ref()
            .unwrap()
            .id
            .clone();
        let still = self.images.reduce;
        if let Some(l) = &mut self.live {
            l.reading.flash = (!still).then_some(Flash {
                id: head,
                rows,
                start: None,
                fade: 255,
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

    /// The rows of the block a jump reached and their wash: `--accent-soft`,
    /// the accent at 14 % (12 % on light themes). Painting asks once a frame.
    pub(super) fn wash(&self) -> Option<(std::ops::Range<usize>, Color)> {
        let f = self.live.as_ref()?.reading.flash.as_ref()?;
        let c = self.appearance.colors[7];
        let soft = if self.appearance.light() { 31 } else { 36 };
        let alpha = (soft * u32::from(f.fade) / 255) as u8;
        Some((f.rows.clone(), Color::rgba(c.r, c.g, c.b, alpha)))
    }
    #[cfg(test)]
    pub(super) fn flash(&self, i: usize) -> Option<Color> {
        self.wash()
            .filter(|(rows, _)| rows.contains(&i))
            .map(|(_, c)| c)
    }

    pub(super) fn tick_reading(&mut self, now: u64) -> bool {
        self.reach_end();
        let Some(l) = &mut self.live else {
            return false;
        };
        let Some(f) = &mut l.reading.flash else {
            return false;
        };
        let age = now.saturating_sub(*f.start.get_or_insert(now));
        let hold = FLASH_MS * 7 / 10;
        if age >= FLASH_MS {
            l.reading.flash = None;
        } else {
            f.fade = (255 * (FLASH_MS - age.max(hold)) / (FLASH_MS - hold)) as u8;
        }
        true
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
