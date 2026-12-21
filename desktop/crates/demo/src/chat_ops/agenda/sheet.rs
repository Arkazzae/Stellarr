//! The agenda's own dialog surface: a message beside a month grid and a time,
//! as the web draws its schedule popover. Buttons stay `Tools` choices, so
//! busy state, results and thread destinations follow the shared dialog path.
use super::*;
use event_card::{Card, List};
use event_sheet::EventSheet;
use inbox::Inbox;
use picker::{Hit, Part, Picker};
use queue::Queue;
use stellarr_client::chat_ops::agenda::clock::Date;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::chat_ops) enum Slot {
    Text,
    Picker(Part),
    Choice(usize),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Slot(Slot),
    Day(Date),
}
pub(in crate::chat_ops) struct Sheet {
    notes: Vec<String>,
    pub text: Option<Draft>,
    pub picker: Option<Picker>,
    /// The first choice is the filled button that Enter presses.
    primary: bool,
    pub focus: Slot,
    scroll: u32,
    down: Option<Target>,
    /// The event form, which lays itself out in place of the fields above.
    pub event: Option<Box<EventSheet>>,
    /// The inbox card, drawn in place of the dialog.
    pub inbox: Option<Box<Inbox>>,
    /// One event's card over the room.
    pub card: Option<Box<Card>>,
    /// The list of coming events.
    pub list: Option<Box<List>>,
    /// The channel's scheduled messages as a dialog.
    pub queue: Option<Box<Queue>>,
}
const PAD: u32 = 14;
const BUTTON: u32 = 36;
const NOTE: u32 = 19;
impl Sheet {
    pub(in crate::chat_ops) fn new(
        notes: Vec<String>,
        text: Option<String>,
        picker: Option<Picker>,
        primary: bool,
    ) -> Self {
        let focus = if text.is_some() {
            Slot::Text
        } else if picker.is_some() {
            Slot::Picker(Part::Grid)
        } else {
            Slot::Choice(0)
        };
        Self {
            notes,
            text: text.map(picker::draft),
            picker,
            primary,
            focus,
            scroll: 0,
            down: None,
            event: None,
            inbox: None,
            card: None,
            list: None,
            queue: None,
        }
    }
    pub(in crate::chat_ops) fn inbox(inbox: Inbox) -> Self {
        Self {
            inbox: Some(Box::new(inbox)),
            ..Self::new(vec![], None, None, false)
        }
    }
    pub(in crate::chat_ops) fn loading_inbox() -> Self {
        Self::inbox(Inbox::loading())
    }
    pub(in crate::chat_ops) fn card(card: Card) -> Self {
        Self {
            card: Some(Box::new(card)),
            ..Self::new(vec![], None, None, false)
        }
    }
    pub(in crate::chat_ops) fn list(list: List) -> Self {
        Self {
            list: Some(Box::new(list)),
            ..Self::new(vec![], None, None, false)
        }
    }
    pub(in crate::chat_ops) fn queue(queue: Queue) -> Self {
        Self {
            queue: Some(Box::new(queue)),
            ..Self::new(vec![], None, None, false)
        }
    }
    pub(in crate::chat_ops) fn event(form: EventSheet) -> Self {
        Self {
            event: Some(Box::new(form)),
            ..Self::new(vec![], None, None, true)
        }
    }
    /// Tab order: the message, the month's arrows, the days, the time, then
    /// the buttons as they stand from left to right.
    fn slots(&self, t: &Tools) -> Vec<Slot> {
        let mut slots = vec![];
        if self.text.is_some() {
            slots.push(Slot::Text)
        }
        if let Some(p) = &self.picker {
            slots.extend([Part::Prev, Part::Next, Part::Grid].map(Slot::Picker));
            if p.time.is_some() {
                slots.push(Slot::Picker(Part::Time))
            }
        }
        slots.extend(order(t, self.primary).into_iter().map(Slot::Choice));
        slots
    }
    fn blocked(&self) -> bool {
        self.picker.as_ref().is_some_and(|p| p.checked().is_err())
    }
}
/// Buttons left to right: other actions, Cancel, then the primary one.
fn order(t: &Tools, primary: bool) -> Vec<usize> {
    let close = t.choices.len().saturating_sub(1);
    let start = usize::from(primary);
    let mut list: Vec<usize> = (start..close).collect();
    list.push(close);
    if primary && close > 0 {
        list.push(0)
    }
    list
}
fn label(t: &Tools, i: usize) -> &str {
    match t.choices.get(i) {
        Some((_, Pick::Close)) => web!("common.cancel"),
        Some((name, _)) => name,
        None => "",
    }
}
struct Layout {
    frame: Rect,
    body: Rect,
    title: i32,
    notes: Vec<(i32, String)>,
    text: Option<Rect>,
    picker: Option<Rect>,
    error: Vec<(i32, String)>,
    buttons: Vec<(usize, Rect)>,
    limit: u32,
}
impl Layout {
    fn hit(&self, sheet: &Sheet, x: i32, y: i32) -> Option<Target> {
        if !self.body.contains(x, y) {
            return None;
        }
        if let Some((i, _)) = self.buttons.iter().find(|(_, r)| r.contains(x, y)) {
            return Some(Target::Slot(Slot::Choice(*i)));
        }
        if self.text.is_some_and(|r| r.contains(x, y)) {
            return Some(Target::Slot(Slot::Text));
        }
        let (p, r) = (sheet.picker.as_ref()?, self.picker?);
        Some(match p.hit(r, x, y)? {
            Hit::Part(part) => Target::Slot(Slot::Picker(part)),
            Hit::Day(day) => Target::Day(day),
        })
    }
    fn rect(&self, sheet: &Sheet, slot: Slot) -> Option<Rect> {
        match slot {
            Slot::Text => self.text,
            Slot::Picker(Part::Time) => Some(sheet.picker.as_ref()?.time_rect(self.picker?)),
            Slot::Picker(Part::Grid) => self.picker,
            Slot::Picker(_) => self
                .picker
                .map(|r| Rect::new(r.x, r.y, r.width, picker::HEAD)),
            Slot::Choice(i) => self.buttons.iter().find(|(j, _)| *j == i).map(|b| b.1),
        }
    }
}
impl ChatScene {
    fn agenda_layout(&self) -> Option<Layout> {
        let t = &self.tools;
        let sheet = t.agenda.as_deref()?;
        if !t.is_open()
            || t.transferring
            || sheet.event.is_some()
            || sheet.inbox.is_some()
            || sheet.card.is_some()
            || sheet.list.is_some()
            || sheet.queue.is_some()
        {
            return None;
        }
        let g = &self.geometry;
        let w = g.w.saturating_sub(24).min(380);
        let inner = w.saturating_sub(2 * PAD);
        let inset = self.voice_inset();
        let available = g.h.saturating_sub(inset + 24);
        let mut y = 0;
        let title = y;
        y += 34;
        let mut notes = vec![];
        for note in &sheet.notes {
            for line in wrap(note, 13, inner.max(1)) {
                notes.push((y, line.to_owned()));
                y += NOTE as i32;
            }
        }
        if !notes.is_empty() {
            y += 8;
        }
        let text = sheet.text.as_ref().map(|_| {
            let r = Rect::new(0, y + 20, inner, 40);
            y += 72;
            r
        });
        let picker = sheet.picker.as_ref().map(|p| {
            let r = Rect::new(0, y, inner, p.height(inner));
            y += r.height as i32 + 14;
            r
        });
        let message = if t.busy {
            tr!(
                "Wysyłanie żądania…",
                "Sending request…",
                "Anfrage wird gesendet…"
            )
        } else {
            t.error.as_str()
        };
        let mut error = vec![];
        for line in wrap(message, 13, inner.max(1)) {
            error.push((y, line.to_owned()));
            y += NOTE as i32;
        }
        if !error.is_empty() {
            y += 8;
        }
        let mut buttons: Vec<(usize, Rect)> = vec![];
        let mut row: Vec<(usize, u32)> = vec![];
        let place = |row: &mut Vec<(usize, u32)>, buttons: &mut Vec<(usize, Rect)>, y: i32| {
            let total: u32 = row.iter().map(|b| b.1 + 8).sum::<u32>().saturating_sub(8);
            let mut x = inner.saturating_sub(total) as i32;
            for (i, bw) in row.drain(..) {
                buttons.push((i, Rect::new(x, y, bw, BUTTON)));
                x += bw as i32 + 8;
            }
        };
        let mut used = 0;
        for i in order(t, sheet.primary) {
            let bw = (width(label(t, i), 14) + 28).min(inner);
            if used > 0 && used + 8 + bw > inner {
                place(&mut row, &mut buttons, y);
                y += BUTTON as i32 + 8;
                used = 0;
            }
            used += bw + if used > 0 { 8 } else { 0 };
            row.push((i, bw));
        }
        place(&mut row, &mut buttons, y);
        y += BUTTON as i32;
        let content = y.max(0) as u32;
        let h = (content + 2 * PAD).min(available.max(120));
        let frame = Rect::new(
            ((g.w - w) / 2) as i32,
            (inset + 12 + available.saturating_sub(h) / 2) as i32,
            w,
            h,
        );
        let body = Rect::new(
            frame.x + PAD as i32,
            frame.y + PAD as i32,
            inner,
            h.saturating_sub(2 * PAD),
        );
        let limit = content.saturating_sub(body.height);
        let dy = body.y - sheet.scroll.min(limit) as i32;
        let shift = |r: Rect| Rect::new(r.x + body.x, r.y + dy, r.width, r.height);
        Some(Layout {
            frame,
            body,
            title: title + dy,
            notes: notes.into_iter().map(|(y, s)| (y + dy, s)).collect(),
            text: text.map(shift),
            picker: picker.map(shift),
            error: error.into_iter().map(|(y, s)| (y + dy, s)).collect(),
            buttons: buttons.into_iter().map(|(i, r)| (i, shift(r))).collect(),
            limit,
        })
    }
    pub(in crate::chat_ops) fn draw_agenda(&self, s: &mut Surface) -> bool {
        let Some(l) = self.agenda_layout() else {
            return self.draw_event_sheet(s)
                || self.draw_inbox(s)
                || self.draw_event_card(s)
                || self.draw_events_list(s)
                || self.draw_queue(s);
        };
        let t = &self.tools;
        let sheet = t.agenda.as_deref().unwrap();
        s.fill(
            Rect::new(0, 0, self.geometry.w, self.geometry.h),
            Color::rgba(0, 0, 0, 150),
        );
        s.rounded(l.frame, 15, PANEL);
        s.border(l.frame, 15, 1, LINE);
        let x = l.body.x;
        s.with_clip(l.body, |s| {
            draw(s, x, l.title, &t.title, 18, INK);
            for (y, line) in &l.notes {
                draw(s, x, *y, line, 13, DIM);
            }
            if let (Some(r), Some(d)) = (l.text, &sheet.text) {
                draw(
                    s,
                    x,
                    r.y - 20,
                    web!("composer.commands.group.message"),
                    13,
                    DIM,
                );
                let focused = sheet.focus == Slot::Text;
                s.rounded(r, 8, FIELD);
                s.border(r, 8, 1, if focused { LILAC } else { LINE });
                let inner = Rect::new(r.x + 10, r.y, r.width.saturating_sub(20), r.height);
                s.with_clip(inner, |s| {
                    let caret = width(&d.body[..d.caret], 14);
                    let left = inner.x
                        - if focused {
                            caret.saturating_sub(inner.width.saturating_sub(4)) as i32
                        } else {
                            0
                        };
                    if focused && d.anchor.is_some() {
                        let sel = d.selection();
                        let a = width(&d.body[..sel.start], 14);
                        let b = width(&d.body[..sel.end], 14);
                        s.fill(
                            Rect::new(left + a as i32, r.y + 10, b.saturating_sub(a), 20),
                            BRAND,
                        );
                    }
                    draw(s, left, r.y + 11, &d.body, 14, INK);
                    if focused {
                        s.fill(Rect::new(left + caret as i32, r.y + 10, 1, 20), LILAC);
                    }
                });
            }
            if let (Some(r), Some(p)) = (l.picker, &sheet.picker) {
                let focus = match sheet.focus {
                    Slot::Picker(part) => Some(part),
                    _ => None,
                };
                p.draw(s, r, focus);
            }
            for (y, line) in &l.error {
                draw(s, x, *y, line, 13, if t.busy { DIM } else { RED });
            }
            let blocked = sheet.blocked() || t.busy;
            for (i, r) in &l.buttons {
                let primary = sheet.primary && *i == 0;
                let focused = sheet.focus == Slot::Choice(*i);
                let (fill, ink) = match (primary, blocked) {
                    (true, false) => (BRAND, ON_BRAND),
                    (true, true) => (OVER, DIM),
                    _ => (OVER, INK),
                };
                s.rounded(*r, 8, fill);
                if focused {
                    s.border(*r, 8, 1, LILAC)
                }
                let name = label(t, *i);
                s.with_clip(*r, |s| {
                    let dx = r.width.saturating_sub(width(name, 14)) / 2;
                    draw(s, r.x + dx as i32, r.y + 9, name, 14, ink)
                });
            }
        });
        true
    }
    fn focus_agenda(&mut self, slot: Slot) {
        let layout = self.agenda_layout();
        let Some(sheet) = self.tools.agenda.as_deref_mut() else {
            return;
        };
        sheet.focus = slot;
        if slot == Slot::Picker(Part::Time)
            && let Some(time) = sheet.picker.as_mut().and_then(|p| p.time.as_mut())
        {
            time.anchor = Some(0);
            time.caret = time.body.len();
        }
        let Some(l) = layout else { return };
        if let Some(r) = l.rect(sheet, slot) {
            let top = r.y - l.body.y;
            let bottom = top + r.height as i32 - l.body.height as i32;
            let delta = if top < 0 { top } else { bottom.max(0) };
            sheet.scroll = sheet
                .scroll
                .min(l.limit)
                .saturating_add_signed(delta)
                .min(l.limit);
        }
    }
    fn press_agenda(&mut self, slot: Slot) {
        let t = &mut self.tools;
        let Some(sheet) = t.agenda.as_deref_mut() else {
            return;
        };
        let primary = sheet.primary;
        match slot {
            Slot::Picker(part @ (Part::Prev | Part::Next)) => {
                if let Some(p) = &mut sheet.picker {
                    p.shift(if part == Part::Prev { -1 } else { 1 })
                }
            }
            Slot::Text | Slot::Picker(_) if primary => self.choose(0),
            Slot::Choice(i) => self.choose(i),
            _ => {}
        }
    }
    /// Input while a request runs. The event card keeps its own rules for
    /// that; the other cards still follow the pointer and close on Escape.
    pub(in crate::chat_ops) fn agenda_busy_event(&mut self, e: &Event) -> bool {
        let Some(sheet) = self.tools.agenda.as_deref() else {
            return false;
        };
        if sheet.card.is_some() {
            return self.event_card_event(e);
        }
        if sheet.inbox.is_none()
            && sheet.list.is_none()
            && sheet.event.is_none()
            && sheet.queue.is_none()
        {
            return false;
        }
        match e {
            Event::Move(x, y) => self.pointer = Some((*x, *y)),
            Event::Leave | Event::Blur => self.pointer = None,
            Event::Key(Key::Escape) => self.tools = Tools::default(),
            _ => {}
        }
        true
    }
    /// Pointer, keyboard and text for the open agenda sheet. Returns false
    /// when no sheet is open, so the shared dialog handles the event.
    pub(in crate::chat_ops) fn agenda_event(&mut self, e: &Event) -> bool {
        let Some(layout) = self.agenda_layout() else {
            return self.event_sheet_event(e)
                || self.inbox_event(e)
                || self.event_card_event(e)
                || self.events_list_event(e)
                || self.queue_event(e);
        };
        let t = &mut self.tools;
        let sheet = t.agenda.as_deref_mut().unwrap();
        let focus = sheet.focus;
        // Typing goes to the field with focus; the time takes digits only.
        match (focus, e) {
            (Slot::Text, Event::Text(value)) => {
                if let Some(d) = &mut sheet.text {
                    d.insert(&value.replace(['\n', '\r'], " "))
                }
                t.error.clear();
                return true;
            }
            (Slot::Picker(Part::Time), Event::Text(value)) => {
                if let Some(p) = &mut sheet.picker {
                    p.text(value)
                }
                t.error.clear();
                return true;
            }
            (
                Slot::Text,
                Event::Key(
                    k @ (Key::Left
                    | Key::Right
                    | Key::Home
                    | Key::End
                    | Key::Backspace
                    | Key::Delete
                    | Key::SelectAll),
                ),
            ) => {
                if let Some(d) = &mut sheet.text {
                    if *k == Key::SelectAll {
                        d.anchor = Some(0);
                        d.caret = d.body.len();
                    } else {
                        d.edit(*k)
                    }
                }
                t.error.clear();
                return true;
            }
            (Slot::Text, Event::Extend(k)) => {
                if let Some(d) = &mut sheet.text {
                    d.move_key(*k, true)
                }
                return true;
            }
            (
                Slot::Picker(Part::Time),
                Event::Key(
                    k @ (Key::Left
                    | Key::Right
                    | Key::Home
                    | Key::End
                    | Key::Backspace
                    | Key::Delete
                    | Key::SelectAll),
                ),
            ) => {
                if let Some(p) = &mut sheet.picker {
                    p.edit(*k)
                }
                t.error.clear();
                return true;
            }
            (Slot::Picker(part), Event::Key(k))
                if sheet.picker.as_mut().is_some_and(|p| p.key(part, *k)) =>
            {
                t.error.clear();
                return true;
            }
            _ => {}
        }
        match e {
            Event::Move(x, y) => self.pointer = Some((*x, *y)),
            Event::Leave | Event::Blur => {
                self.pointer = None;
                sheet.down = None;
            }
            Event::Down => {
                sheet.down = self.pointer.and_then(|(x, y)| layout.hit(sheet, x, y));
            }
            Event::Up => {
                let hit = self.pointer.and_then(|(x, y)| layout.hit(sheet, x, y));
                let Some(target) = sheet.down.take().filter(|d| Some(*d) == hit) else {
                    return true;
                };
                match target {
                    Target::Day(day) => {
                        if let Some(p) = &mut sheet.picker {
                            p.choose(day);
                        }
                        sheet.focus = Slot::Picker(Part::Grid);
                    }
                    Target::Slot(slot @ (Slot::Text | Slot::Picker(Part::Time))) => {
                        self.focus_agenda(slot)
                    }
                    Target::Slot(slot) => {
                        sheet.focus = slot;
                        self.press_agenda(slot)
                    }
                }
            }
            Event::Scroll(d) => {
                sheet.scroll = sheet
                    .scroll
                    .min(layout.limit)
                    .saturating_add_signed((*d).clamp(-240, 240) as i32)
                    .min(layout.limit)
            }
            Event::Key(Key::PageUp | Key::PageDown) => {
                let page = layout.body.height.saturating_sub(30).max(1) as i32;
                let sign = if matches!(e, Event::Key(Key::PageUp)) {
                    -1
                } else {
                    1
                };
                sheet.scroll = sheet
                    .scroll
                    .min(layout.limit)
                    .saturating_add_signed(sign * page)
                    .min(layout.limit)
            }
            Event::Tab { reverse } => {
                let tools: &Tools = t;
                let slots = tools
                    .agenda
                    .as_deref()
                    .map(|s| s.slots(tools))
                    .unwrap_or_default();
                let at = slots.iter().position(|s| *s == focus).unwrap_or(0);
                let n = slots.len().max(1);
                let next = if *reverse {
                    (at + n - 1) % n
                } else {
                    (at + 1) % n
                };
                if let Some(slot) = slots.get(next).copied() {
                    self.focus_agenda(slot)
                }
            }
            Event::Key(Key::Enter | Key::Submit) => self.press_agenda(focus),
            Event::Key(Key::Escape) => self.tools = Tools::default(),
            _ => {}
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scheduled_sheet_refuses_empty_or_past_and_picks_by_pointer() {
        use stellarr_client::chat_ops::agenda::clock::{Date, TimeZone};
        let mut c = ChatScene::connected(320, 700, "S".into(), "Me".into(), vec!["general".into()]);
        super::choose(&mut c.tools, Step::Message, 320);
        c.choose(0);
        assert!(c.take_action().is_none());
        assert_eq!(c.tools.error, web!("composer.schedule.refused.content"));
        c.event(Event::Text("Przegląd".into()), 0);
        assert!(c.tools.error.is_empty());
        // Hold the clock still on Thursday 26 November 2026, 16:30 in Warsaw.
        let warsaw = TimeZone::get("Europe/Warsaw").unwrap();
        let now = "2026-11-26T15:30:00Z".parse().ok();
        c.tools.agenda.as_deref_mut().unwrap().picker = Some(Picker::schedule(warsaw, now, None));
        let l = c.agenda_layout().unwrap();
        let r = l.picker.unwrap();
        // Click the 30th: Monday of the last full week of the grid.
        let target = Date::new(2026, 11, 30).unwrap();
        let (x, y) = (r.x..r.x + r.width as i32)
            .step_by(4)
            .flat_map(|x| (r.y..r.y + r.height as i32).step_by(4).map(move |y| (x, y)))
            .find(|&(x, y)| {
                c.tools
                    .agenda
                    .as_deref()
                    .unwrap()
                    .picker
                    .as_ref()
                    .unwrap()
                    .hit(r, x, y)
                    == Some(Hit::Day(target))
            })
            .unwrap();
        for e in [Event::Move(x, y), Event::Down, Event::Up] {
            c.event(e, 0);
        }
        let sheet = c.tools.agenda.as_deref().unwrap();
        assert_eq!(sheet.picker.as_ref().unwrap().day, target);
        assert_eq!(sheet.focus, Slot::Picker(Part::Grid));
        // Tab to the time, type a new one, and Enter schedules it.
        c.event(Event::Tab { reverse: false }, 0);
        c.event(Event::Text("18:15".into()), 0);
        c.event(Event::Key(Key::Enter), 0);
        assert!(
            matches!(c.take_action(), Some(Action::Chat(0,Op::Agenda(stellarr_client::chat_ops::agenda::Request::Save(None,body,at)))) if body=="Przegląd" && at=="2026-11-30 17:15")
        );
        c.chat_result(0, ResultView::Error("offline"));
        let sheet = c.tools.agenda.as_deref_mut().unwrap();
        let p = sheet.picker.as_mut().unwrap();
        p.choose(Date::new(2026, 11, 26).unwrap());
        p.time = Some(picker::draft("16:00".into()));
        c.choose(0);
        assert!(c.take_action().is_none());
        assert_eq!(c.tools.error, web!("composer.schedule.passed"));
        c.draw(&mut Surface::new(320, 700));
        c.event(Event::Key(Key::Escape), 0);
        assert!(!c.tools.is_open());
    }
}
