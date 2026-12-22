//! The bar over the channel's field, web `ScheduledBar`: how many of the
//! author's messages wait to go out here and when the first one does, with
//! **Pokaż** opening their list. It stands while any wait, with no timeout,
//! and reads the list the scene keeps current from the hub.
use super::*;
use stellarr_client::chat_ops::agenda::{
    Scheduled,
    clock::{TimeZone, Timestamp},
};
use stellarr_ui::text::{Face, LineBox};

/// Web `.bar`: 36 px tall, its last pixel over the box's border.
const HEIGHT: i32 = 36;
/// What the bar takes from the conversation above the field.
const RESERVE: i32 = HEIGHT - 1;
/// Its line and the 12 px before the clock.
const LEAD: i32 = 1 + 12;
/// Web `.barText b` and `.barShow`: 13 px at 550.
fn strong() -> Face {
    Face::new(13, 550)
}

/// What waits for one place: how many, and when the soonest goes out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Waiting {
    pub(crate) count: usize,
    pub(crate) next: Option<Timestamp>,
}
impl Waiting {
    /// The pending ones among `rows` that `here` accepts; failed messages
    /// are left to the list, as on the web.
    pub(crate) fn among(rows: &[Scheduled], here: impl Fn(&Scheduled) -> bool) -> Option<Self> {
        let mut count = 0;
        let mut next = None;
        for row in rows.iter().filter(|r| r.state == "pending" && here(r)) {
            count += 1;
            if let Some(at) = clock::parse(&row.send_at) {
                next = Some(next.map_or(at, |n: Timestamp| n.min(at)));
            }
        }
        (count > 0).then_some(Self { count, next })
    }
    /// Web `scheduled.bar.*`: the count in ink, then where and when, as in
    /// "2 zaplanowane" and "na tym kanale, jutro o 9:00".
    pub(crate) fn words(&self, place: &str, now: Timestamp, zone: &TimeZone) -> (String, String) {
        let count = language::counted(
            self.count as u64,
            ["zaplanowana", "zaplanowane", "zaplanowanych"],
            ["scheduled", "scheduled"],
            ["geplante Nachricht", "geplante Nachrichten"],
        );
        let rest = match self.next {
            Some(at) => format!("{place}, {}", picker::when_phrase(at, now, zone)),
            None => place.into(),
        };
        (count, rest)
    }
}

/// The bar's frame over `field`, inset as the web's margin is.
pub(crate) fn frame(field: Rect) -> Rect {
    Rect::new(
        field.x + 14,
        field.y - RESERVE,
        field.width.saturating_sub(28),
        HEIGHT as u32,
    )
}
/// **Pokaż** at the bar's right end: 30 px tall, 10 px either side, and as
/// everything in the bar in the middle of what its line leaves.
pub(crate) fn show_button(bar: Rect) -> Rect {
    let w = strong().width(web!("scheduled.bar.show")) + 20;
    Rect::new(bar.x + bar.width as i32 - 7 - w as i32, bar.y + 4, w, 30)
}
/// Paints the bar: the raised surface with its top corners rounded and no
/// bottom edge, the accent clock, the count in ink and the rest muted.
pub(crate) fn paint(
    s: &mut Surface,
    bar: Rect,
    show: Rect,
    (count, rest): (&str, &str),
    hover: bool,
    focus: bool,
    line: Color,
) {
    let body = Rect::new(bar.x, bar.y, bar.width, bar.height + 10);
    s.with_clip(bar, |s| {
        s.rounded(body, 10, PANEL);
        s.border(body, 10, 1, line);
    });
    let x = bar.x + LEAD;
    stellarr_ui::icons::draw(s, "clock", x, bar.y + 11, 15, LILAC);
    let x = x + 15 + 8;
    let end = show.x - 8;
    let y = LineBox::centred(13, bar.y + 1, bar.height - 1);
    let plain = Face::regular(13);
    // One line in two weights, in 1/64 pixels.
    let lead = (strong().run_advance(count) + plain.run_advance(" ")) as i64;
    if lead >= i64::from(end - x) << 6 {
        crate::view::label_face(s, x, y, end, count, strong(), INK);
    } else {
        strong().draw(s, x, y, count, INK);
        let pen = (i64::from(x) << 6) + lead;
        crate::view::label_run(s, pen, y, end, rest, plain, BODY)
    }
    if hover {
        s.rounded(show, 6, OVER)
    }
    if focus {
        s.border(show, 6, 2, LILAC)
    }
    let label = web!("scheduled.bar.show");
    let color = if hover { INK } else { BODY };
    strong().draw(s, show.x + 10, y, label, color);
}

impl ChatScene {
    /// What the author has waiting for the channel on screen, its threads
    /// included, while its field is shown.
    pub(crate) fn waiting_here(&self) -> Option<Waiting> {
        // A recording has the box to itself.
        if self.live.is_none() || self.no_text() || self.panel.reading() || self.taping() {
            return None;
        }
        let active = self.active;
        Waiting::among(self.scheduled.as_deref()?, |r| {
            r.target.channel_index == Some(active)
        })
    }
    /// How much the bar takes from the conversation above the field.
    pub(crate) fn waiting_reserve(&self) -> u32 {
        if self.waiting_here().is_some() {
            RESERVE as u32
        } else {
            0
        }
    }
    /// The top of what stands on the field: the bar, the time's strip, or
    /// the field itself.
    pub(crate) fn over_field(&self) -> i32 {
        self.channel_base().y - self.waiting_reserve() as i32
    }
    /// **Pokaż**, after the reply bar's buttons and before the field's.
    pub(crate) fn waiting_controls(&self, list: &mut Vec<(Control, Rect)>) {
        if self.waiting_here().is_some() {
            let bar = frame(self.channel_base());
            list.push((Control::ShowScheduled, show_button(bar)));
        }
    }
    /// The bar's words now, for the painter and for assistive technology.
    pub(crate) fn waiting_words(&self) -> Option<(String, String)> {
        let w = self.waiting_here()?;
        let place = web!("scheduled.bar.place.channel");
        Some(w.words(place, Timestamp::now(), &clock::zone()))
    }
    /// Whether **Pokaż**, which has the focus or not, wears its ring: after a
    /// key alone, and not under the list, which takes the focus as it opens.
    fn waiting_ring(&self, focused: bool) -> bool {
        self.keyed(focused) && !self.tools.is_open()
    }
    pub(crate) fn paint_waiting(&self, s: &mut Surface, list: &[(Control, Rect)]) {
        let Some((count, rest)) = self.waiting_words() else {
            return;
        };
        let Some(&(_, show)) = list.iter().find(|p| p.0 == Control::ShowScheduled) else {
            return;
        };
        let c = Some(Control::ShowScheduled);
        paint(
            s,
            frame(self.channel_base()),
            show,
            (&count, &rest),
            self.focus.hovered == c,
            self.waiting_ring(self.focus.focused == c),
            self.role_tint(4, 15),
        );
    }
    /// What the author has waiting for the conversation on screen, while
    /// its field can schedule.
    pub(crate) fn dm_waiting(&self) -> Option<Waiting> {
        let id = self.dm_schedule_place()?;
        Waiting::among(self.scheduled.as_deref()?, |r| {
            r.target.conversation_id.as_deref() == Some(id)
        })
    }
    /// How much the bar lifts the conversation above its field.
    pub(crate) fn dm_waiting_reserve(&self) -> i32 {
        if self.dm_waiting().is_some() {
            RESERVE
        } else {
            0
        }
    }
    /// **Pokaż** over a conversation's field.
    pub(crate) fn dm_waiting_show(&self, field: Rect) -> Option<Rect> {
        self.dm_waiting().map(|_| show_button(frame(field)))
    }
    pub(crate) fn paint_dm_waiting(&self, s: &mut Surface, field: Rect, hover: bool, focus: bool) {
        let Some(w) = self.dm_waiting() else {
            return;
        };
        let place = web!("scheduled.bar.place.conversation");
        let (count, rest) = w.words(place, Timestamp::now(), &clock::zone());
        let bar = frame(field);
        let line = self.role_tint(4, 15);
        paint(
            s,
            bar,
            show_button(bar),
            (&count, &rest),
            hover,
            self.waiting_ring(focus),
            line,
        );
    }
    /// What the author has waiting for the open thread: replies to its
    /// first message in its channel, as the web's thread place counts them.
    pub(crate) fn thread_waiting(&self) -> Option<Waiting> {
        let (channel, root) = self.panel.thread_place()?;
        self.live.as_ref().filter(|_| !self.taping_thread())?;
        Waiting::among(self.scheduled.as_deref()?, |r| {
            r.target.channel_index == Some(channel) && r.in_thread(root)
        })
    }
    /// How much the bar lifts the thread's replies above its field.
    pub(crate) fn thread_waiting_reserve(&self) -> i32 {
        if self.thread_waiting().is_some() {
            RESERVE
        } else {
            0
        }
    }
    /// **Pokaż** over the thread's field. `base` is the box lifted to where
    /// what stands on it begins: `ThreadBox::base`.
    pub(crate) fn thread_waiting_show(&self, base: Rect) -> Option<Rect> {
        self.thread_waiting().map(|_| show_button(frame(base)))
    }
    /// The thread bar's words now, in the web's words for a thread.
    pub(crate) fn thread_waiting_words(&self) -> Option<(String, String)> {
        let w = self.thread_waiting()?;
        let place = web!("scheduled.bar.place.thread");
        Some(w.words(place, Timestamp::now(), &clock::zone()))
    }
    pub(crate) fn paint_thread_waiting(
        &self,
        s: &mut Surface,
        base: Rect,
        (hover, focus): (bool, bool),
    ) {
        let Some((count, rest)) = self.thread_waiting_words() else {
            return;
        };
        let bar = frame(base);
        let line = self.role_tint(4, 15);
        paint(
            s,
            bar,
            show_button(bar),
            (&count, &rest),
            hover,
            self.waiting_ring(focus),
            line,
        );
    }
    /// The bars come and go with what waits on the channel on screen and in
    /// its open thread; what lies above each makes room for it.
    pub(super) fn waiting_changed(&mut self, before: (Option<Waiting>, Option<Waiting>)) {
        if before.0.is_some() != self.waiting_here().is_some() {
            self.relayout()
        }
        if before.1.is_some() != self.thread_waiting().is_some() {
            self.fit_thread()
        }
    }
}

#[cfg(test)]
mod tests;
