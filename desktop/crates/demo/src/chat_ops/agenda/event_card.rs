//! One event's card in a window over the room, the question before it is
//! cancelled, and the list of the coming ones, as the web draws them.
mod access;
use super::*;
use crate::chat_ops::event::{Card, OVER_CARD, Phase, leaf, line_at, list_line, phase, px};
use crate::chat_ops::{EventHome, EventPart, EventPlace};
use crate::controls::{Button, Look};
use stellarr_client::chat_ops::agenda::{
    Meeting,
    clock::{TimeZone, Timestamp},
    events::Version,
};
use stellarr_ui::text::Face;

/// The list of coming events is 340 px wide at most.
const LIST: u32 = 340;
/// A row's calendar leaf, and how tall a row is before the events are read.
const PAGE: (u32, u32) = (42, 50);
const WAITING: u32 = 70;
/// Its name, what is under it, the mark at its end and "Nowe".
const NAME: Face = Face::new(14, 600);
const ABOUT: Face = Face::new(12, 400).and_a_half();
const MARK: Face = Face::new(12, 600);
const CREATE: Face = Face::new(13, 550);

/// What the window offers beside the card's own parts: the way out once the
/// event is gone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::chat_ops) enum Spot {
    Part(EventPart),
    Close,
}
/// One event's card on its own, over the room.
#[derive(Default)]
pub(in crate::chat_ops) struct Window {
    id: String,
    /// None while it is read, and after it could not be: then it is gone.
    pub shown: Option<Card>,
    pub focus: Option<Spot>,
    down: Option<Spot>,
}
impl Window {
    fn loading(id: String) -> Self {
        Self {
            id,
            ..Self::default()
        }
    }
}
/// The words that an event is gone, each line as many hundredths of a pixel
/// under the frame's top, and the way out.
struct Gone {
    frame: Rect,
    title: Vec<(u32, &'static str)>,
    body: Vec<(u32, &'static str)>,
    close: Rect,
}
/// Its `h2`: 17 px at 650, set at 1.6.
const TITLE: Face = Face::new(17, 650);
const BODY_TEXT: Face = Face::new(14, 400);

impl ChatScene {
    fn window(&self) -> Option<&Window> {
        let t = &self.tools;
        t.is_open().then_some(())?;
        t.agenda.as_deref()?.card.as_deref()
    }
    fn window_mut(&mut self) -> Option<&mut Window> {
        self.tools.agenda.as_deref_mut()?.card.as_deref_mut()
    }
    /// The card in the window over the room.
    pub(in crate::chat_ops) fn window_event(&self) -> Option<&Card> {
        self.window()?.shown.as_ref()
    }
    pub(in crate::chat_ops) fn window_event_mut(&mut self) -> Option<&mut Card> {
        self.window_mut()?.shown.as_mut()
    }
    /// Where the window's card is drawn: in the middle of the page, 24 px
    /// off its top at least.
    fn window_place(&self) -> Option<EventPlace> {
        let w = self.window()?;
        let (card, g) = (w.shown.as_ref()?, &self.geometry);
        let wide = g.w.saturating_sub(32).min(420);
        let tall = card.height(wide) - OVER_CARD;
        let top = ((g.h as i32 - tall as i32) / 2).max(24);
        let part = |spot| match spot {
            Some(Spot::Part(part)) => Some(part),
            _ => None,
        };
        let free = self.tools.ask.is_none() && self.shell.menu.is_none();
        Some(EventPlace {
            x: (g.w as i32 - wide as i32) / 2,
            y: top - OVER_CARD as i32,
            w: wide,
            pointer: self.pointer.filter(|_| free),
            down: w.down.is_some(),
            focus: part(w.focus).filter(|_| free && self.focus_visible()),
        })
    }
    /// What the window says once its event could not be read.
    fn gone_layout(&self) -> Option<Gone> {
        let (g, t) = (&self.geometry, &self.tools);
        self.window()
            .filter(|w| w.shown.is_none() && !t.busy && t.ask.is_none())?;
        let w = g.w.saturating_sub(32).min(400);
        let inner = w.saturating_sub(50).max(1);
        // From the frame's top, in hundredths of a pixel.
        let mut at = 100 * 23;
        let lines = |at: &mut u32, face: Face, text: &'static str, tall: u32| {
            let mut out = vec![];
            for line in face.wrap(text, inner).filter(|line| !line.is_empty()) {
                out.push((*at, line));
                *at += tall;
            }
            out
        };
        let title = lines(&mut at, TITLE, web!("event.goneTitle"), 2720);
        at += 1000;
        let body = lines(&mut at, BODY_TEXT, web!("event.goneBody"), 2100);
        at += 1600;
        let foot = px(at);
        let tall = self.screen().button(36);
        let h = foot as u32 + tall + 23;
        let x = (g.w as i32 - w as i32) / 2;
        let y = ((g.h as i32 - h as i32) / 2).max(24);
        let button = Button::new(Look::Plain, web!("common.close"));
        let wide = crate::controls::Place::Room.width(&button);
        Some(Gone {
            frame: Rect::new(x, y, w, h),
            title,
            body,
            close: Rect::new(x + 25, y + foot, wide, tall),
        })
    }
    pub(in crate::chat_ops) fn draw_event_card(&self, s: &mut Surface) -> bool {
        let Some(window) = self.window() else {
            return false;
        };
        let (g, tones) = (&self.geometry, &self.appearance.tones);
        let page = Rect::new(0, 0, g.w, g.h);
        let dim = |s: &mut Surface| s.fill(page, tones.scrim_strong);
        // Nothing shows until the event is read.
        if let (Some(at), Some(card)) = (self.window_place(), &window.shown) {
            dim(s);
            let r = card.frame(&at);
            s.shadow(r, 12, 34, 90, tones.elev_modal);
            self.paint_event(s, card, &at);
        }
        let Some(l) = self.gone_layout() else {
            return true;
        };
        dim(s);
        s.shadow(l.frame, 14, 34, 90, tones.elev_modal);
        s.rounded(l.frame, 14, ROOM);
        s.border(l.frame, 14, 1, tones.line_subtle);
        let x = l.frame.x + 25;
        let words = [
            (&l.title, TITLE, 2720, INK),
            (&l.body, BODY_TEXT, 2100, BODY),
        ];
        for (lines, face, tall, ink) in words {
            for (top, line) in lines {
                face.draw(s, x, line_at(face, l.frame.y, *top, tall), line, ink);
            }
        }
        let kit = self.kit(crate::controls::Place::Room, ROOM);
        let state = crate::controls::State {
            hot: self.pointer.is_some_and(|(x, y)| l.close.contains(x, y)),
            down: window.down == Some(Spot::Close),
            focus: self.keyed(window.focus == Some(Spot::Close)),
            off: false,
        };
        let close = Button::new(Look::Plain, web!("common.close"));
        kit.button(s, l.close, &close, state);
        true
    }
    /// Keyboard order: what the open layer offers, top to bottom.
    fn window_spots(&self) -> Vec<(Spot, Rect)> {
        if let Some(l) = self.gone_layout() {
            return vec![(Spot::Close, l.close)];
        }
        let (Some(at), Some(card)) = (self.window_place(), self.window_event()) else {
            return vec![];
        };
        (card.parts((at.x, at.y), at.w).into_iter())
            .map(|(part, r)| (Spot::Part(part), r))
            .collect()
    }
    /// The question before event `id` is cancelled: over its window, or on
    /// its own.
    pub(crate) fn ask_event_cancel(&mut self, id: String) {
        let Some(e) = self.meetings.get(&id) else {
            return;
        };
        let op = Op::Agenda(Request::Calendar(Calendar::Cancel(Version::from(e))));
        match self.window_mut().filter(|w| w.id == id) {
            // Where the focus goes back to.
            Some(window) => window.focus = Some(Spot::Part(EventPart::More)),
            None => self.tools.show(web!("event.cancelTitle"), "", vec![]),
        }
        let words = ask::Words {
            title: web!("event.cancelTitle"),
            detail: web!("event.cancelDescription"),
            yes: web!("event.cancel"),
            busy: web!("event.cancelling"),
            failure: web!("event.refused.other"),
            danger: true,
        };
        self.tools.ask(words, op);
    }
    /// Opens the sheet that changes event `e`: its window makes way once the
    /// sheet is read.
    pub(crate) fn edit_event(&mut self, e: &Meeting) {
        let op = Op::Agenda(Request::Calendar(Calendar::Edit(Some(Version::from(e)))));
        if self.window().is_none_or(|w| w.id != e.id) {
            self.tools
                .show(web!("composer.event.editTitle"), "", vec![run("", op)]);
            self.choose(0);
            return;
        }
        self.tools.page = None;
        self.tools.busy = true;
        self.tools.error.clear();
        self.action = Some(Action::Chat(self.active, op));
    }
    fn press_window(&mut self, spot: Spot, r: Rect) {
        match spot {
            Spot::Close => self.tools = Tools::default(),
            _ if self.tools.busy => {}
            Spot::Part(part) => self.event_press(EventHome::Window, part, r),
        }
    }
    /// Keys and pointer for the open window.
    pub(in crate::chat_ops) fn event_card_event(&mut self, e: &Event) -> bool {
        let Some(window) = self.window() else {
            return false;
        };
        let focus = window.focus;
        let frame = match (self.gone_layout(), self.window_place(), &window.shown) {
            (Some(l), ..) => Some(l.frame),
            (None, Some(at), Some(card)) => Some(card.frame(&at)),
            _ => None,
        };
        let spots = self.window_spots();
        let at = |spot: Spot| spots.iter().find(|(s, _)| *s == spot).copied();
        let hit = self.pointer.and_then(|(x, y)| {
            let hit = spots.iter().find(|(_, r)| r.contains(x, y));
            hit.map(|(spot, _)| *spot)
        });
        let window = self.window_mut().unwrap();
        match e {
            Event::Move(x, y) => self.pointer = Some((*x, *y)),
            Event::Leave | Event::Blur => {
                window.down = None;
                self.pointer = None;
            }
            Event::Down => {
                window.down = hit;
                let outside = (self.pointer.zip(frame)).is_none_or(|((x, y), r)| !r.contains(x, y));
                if outside && hit.is_none() {
                    self.tools = Tools::default()
                }
            }
            Event::Up => {
                if let Some((spot, r)) = window.down.take().filter(|d| Some(*d) == hit).and_then(at)
                {
                    window.focus = Some(spot);
                    self.press_window(spot, r)
                }
            }
            Event::Key(key @ (Key::Up | Key::Down)) if !spots.is_empty() => {
                let back = *key == Key::Up;
                let now = focus.and_then(|f| spots.iter().position(|(s, _)| *s == f));
                let n = spots.len();
                let next = match (now, back) {
                    (None, false) => 0,
                    (None, true) => n - 1,
                    (Some(a), false) => (a + 1) % n,
                    (Some(a), true) => (a + n - 1) % n,
                };
                window.focus = Some(spots[next].0);
            }
            Event::Key(Key::Enter | Key::Submit) => {
                if let Some((spot, r)) = focus.and_then(at) {
                    self.press_window(spot, r)
                }
            }
            Event::Text(v) if v == " " => {
                if let Some((spot, r)) = focus.and_then(at) {
                    self.press_window(spot, r)
                }
            }
            Event::Key(Key::Escape) => self.tools = Tools::default(),
            _ => {}
        }
        true
    }
    /// The question's own reply: a cancelled event stays on screen as such.
    /// Returns the view when nothing here asked for it.
    pub(in crate::chat_ops) fn event_card_result(&mut self, view: View) -> Option<View> {
        self.hear_events(&view);
        let asked = self.tools.ask.as_deref().and_then(ask::Ask::op);
        let Some(Op::Agenda(Request::Calendar(Calendar::Cancel(v)))) = asked else {
            return Some(view);
        };
        if !matches!(view, View::Changed(_, Request::Events)) {
            return Some(view);
        }
        let id = v.id.clone();
        self.tools.ask = None;
        match self.window_mut() {
            Some(window) => window.focus = None,
            None => self.tools = Tools::default(),
        }
        self.event_cancelled(&id);
        None
    }
    /// The one way into an event's card: it opens at once and fills when
    /// the event arrives, or says it is gone.
    pub fn open_event(&mut self, id: String) {
        let op = Op::Agenda(Request::Calendar(Calendar::Get(id.clone())));
        self.tools.show(web!("event.tag"), "", vec![run("", op)]);
        self.choose(0);
        let mut window = Window::loading(id);
        window.shown =
            (self.meetings.get(&window.id)).map(|e| Card::new(e.clone(), Timestamp::now()));
        self.tools.agenda = Some(Box::new(Sheet::card(window)));
        self.sync_events();
    }
    /// Opens the list of coming events: under `anchor` when a row in the
    /// rail asks for it, else at the corner of the room.
    pub fn open_events(&mut self, anchor: Option<(i32, i32)>) {
        self.tools.show(
            web!("event.list"),
            "",
            vec![local("", super::Step::Events(anchor))],
        );
        self.choose(0);
    }
    /// An event on another server opens once the app is there: the app takes
    /// this after asking to switch, and opens the card when it arrives.
    pub fn take_event_after_switch(&mut self) -> Option<(usize, String)> {
        self.tools.after_switch.take()
    }
    /// Opens an event from a notice: here at once, or after switching to its
    /// server, as the web does.
    pub(in crate::chat_ops) fn open_event_on(&mut self, server: Option<usize>, id: String) {
        if !self.show_server_side() {
            return;
        }
        match server.filter(|i| *i != self.shell.server) {
            Some(i) => {
                self.tools = Tools::default();
                self.tools.after_switch = Some((i, id));
                self.action = Some(Action::Server(i));
            }
            None => self.open_event(id),
        }
    }
    fn open_card_with(&mut self, e: Meeting) {
        let id = e.id.clone();
        show_event(&mut self.tools, e);
        self.tools.watch = Some(stellarr_client::live::Target::Meeting(id));
        self.sync_events();
    }
}
/// Shows an event in its card, keeping what the window holds open. A reply
/// to the event sheet's save closes it, as the web's window closes.
pub(super) fn show_event(t: &mut Tools, e: Meeting) {
    if t.agenda.as_ref().is_some_and(|s| s.event.is_some()) {
        *t = Tools::default();
        return;
    }
    let mut window = t
        .agenda
        .take()
        .and_then(|s| s.card)
        .map(|b| *b)
        .filter(|w| w.id == e.id)
        .unwrap_or_else(|| Window::loading(e.id.clone()));
    match &mut window.shown {
        Some(card) => card.hear(&e),
        None => window.shown = Some(Card::new(e, Timestamp::now())),
    }
    // A question over the card outlives a new reading of its event.
    let (error, ask) = (std::mem::take(&mut t.error), t.ask.take());
    t.show(web!("event.tag"), "", vec![]);
    (t.error, t.ask) = (error, ask);
    t.agenda = Some(Box::new(Sheet::card(window)));
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::chat_ops) enum Item {
    New,
    Row(usize),
}
/// The coming and running events, soonest first, beside where it was opened.
#[derive(Default)]
pub(in crate::chat_ops) struct List {
    pub rows: Vec<Meeting>,
    loading: bool,
    pub focus: Option<Item>,
    down: Option<Item>,
    scroll: u32,
    /// Where it was opened from: its left edge and top.
    anchor: Option<(i32, i32)>,
    pub now: Option<Timestamp>,
    pub zone: Option<TimeZone>,
}
impl List {
    fn now(&self) -> Timestamp {
        self.now.unwrap_or_else(Timestamp::now)
    }
    /// Ended and cancelled ones leave the list.
    fn shown(&self) -> Vec<usize> {
        let now = self.now();
        let mut shown: Vec<usize> = (0..self.rows.len())
            .filter(|i| matches!(phase(&self.rows[*i], now), Phase::Upcoming | Phase::Live))
            .collect();
        shown.sort_by_key(|i| clock::parse(&self.rows[*i].starts_at));
        shown
    }
}
/// One event in the list: its place, the lines beside its leaf and the mark
/// at its end.
struct ListRow {
    at: usize,
    rect: Rect,
    leaf: (String, String),
    /// These start as many hundredths of a pixel under [ListLayout::down].
    name: (u32, String),
    line: Vec<(u32, String)>,
    text: i32,
    mark: Option<&'static str>,
}
/// The list laid out where it scrolled to, its head included, as the web's
/// scrolls.
struct ListLayout {
    frame: Rect,
    down: i32,
    head: i32,
    new: Option<Rect>,
    rows: Vec<ListRow>,
    /// Where the first row, or the words in its place, starts.
    top: i32,
    limit: u32,
}
impl ListLayout {
    /// What shows: the frame without its border.
    fn view(&self) -> Rect {
        let f = self.frame;
        Rect::new(f.x + 1, f.y + 1, f.width - 2, f.height - 2)
    }
    fn hit(&self, x: i32, y: i32) -> Option<Item> {
        if !self.view().contains(x, y) {
            return None;
        }
        if self.new.is_some_and(|r| r.contains(x, y)) {
            return Some(Item::New);
        }
        let row = self.rows.iter().find(|row| row.rect.contains(x, y));
        row.map(|row| Item::Row(row.at))
    }
}
impl ChatScene {
    fn events_list(&self) -> Option<&List> {
        let t = &self.tools;
        t.is_open().then_some(())?;
        t.agenda.as_deref()?.list.as_deref()
    }
    fn events_list_mut(&mut self) -> Option<&mut List> {
        self.tools.agenda.as_deref_mut()?.list.as_deref_mut()
    }
    fn events_list_items(&self) -> Vec<Item> {
        let Some(list) = self.events_list() else {
            return vec![];
        };
        let mut items = vec![];
        if self.suggestions.allowed("createEvents") {
            items.push(Item::New)
        }
        items.extend(list.shown().into_iter().map(Item::Row));
        items
    }
    /// Beside the rail, level with the row it was opened from; under 768 px
    /// along the foot of the window, over the rail's drawer too.
    fn events_list_layout(&self) -> Option<ListLayout> {
        let list = self.events_list()?;
        let g = &self.geometry;
        let zone = list.zone.clone().unwrap_or_else(clock::zone);
        let now = list.now();
        let narrow = g.w < 768;
        let w = g.w.saturating_sub(24).min(if narrow { g.w } else { LIST });
        let inner = w.saturating_sub(14);
        let shown = if list.loading { vec![] } else { list.shown() };
        let may_create = self.suggestions.allowed("createEvents");
        let head = if may_create { 46 } else { 40 };

        // Down from the frame, in hundredths of a pixel.
        let start = 100 * (7 + head);
        let mut y = start;
        let mut rows: Vec<ListRow> = vec![];
        for at in shown {
            let e = &list.rows[at];
            let mark = if phase(e, now) == Phase::Live {
                Some(web!("event.live"))
            } else {
                match e.mine.as_deref() {
                    Some("signed") => Some(web!("event.signedUpButton")),
                    Some("waiting") => Some(web!("event.onWaitlist")),
                    _ => None,
                }
            };
            let text = 10 + PAGE.0 as i32 + 12;
            let taken = text as u32 + 10 + mark.map_or(0, |m| MARK.width(m) + 12);
            let wide = inner.saturating_sub(taken).max(1);
            let about = list_line(e, &zone, &self.event_place_name(e));
            let about: Vec<_> = ABOUT.wrap(&about, wide).map(str::to_owned).collect();
            let words = 2240 + 200 + 2000 * about.len() as u32;
            let tall = words.max(100 * PAGE.1);
            let first = y + 1000 + (tall - words) / 2;
            let under = first + 2240 + 200;
            rows.push(ListRow {
                at,
                rect: Rect::new(7, px(y), inner, (px(y + 2000 + tall) - px(y)) as u32),
                leaf: leaf(&e.starts_at, &zone),
                name: (first, shell::ellipsize_face(&e.name, NAME, wide)),
                line: (about.into_iter().enumerate())
                    .map(|(n, line)| (under + 2000 * n as u32, line))
                    .collect(),
                text,
                mark,
            });
            y += 2000 + tall;
        }
        if list.loading {
            y += 200 * WAITING;
        } else if rows.is_empty() {
            y += 600 + 2080 + 1200;
        }
        let content = px(y + 700) as u32;
        let (x, top, most) = if narrow {
            let most = 520.min(g.h.saturating_sub(120));
            let foot = g.h as i32 - 12;
            (12, foot - content.min(most) as i32, most)
        } else {
            let (ax, ay) = list.anchor.unwrap_or((crate::SIDE + 8, crate::TOP + 6));
            let x = ax.min(g.w as i32 - w as i32 - 12).max(12);
            let top = ay.min(g.h as i32 - 280 - 12).max(12);
            (x, top, 520.min((g.h as i32 - top - 12).max(0) as u32))
        };
        let frame = Rect::new(x, top, w, content.min(most).max(16));
        let limit = content.saturating_sub(frame.height);
        let dy = top - list.scroll.min(limit) as i32;
        let new = may_create.then(|| {
            let size = CREATE.width(web!("event.new")) + 40;
            Rect::new(x + w as i32 - 17 - size as i32, dy + 15, size, 30)
        });
        for row in &mut rows {
            row.rect.x += x;
            row.rect.y += dy;
            row.text += row.rect.x;
        }
        Some(ListLayout {
            frame,
            down: dy,
            head: dy + 15 + if may_create { 3 } else { 0 },
            new,
            rows,
            top: dy + px(start),
            limit,
        })
    }
    pub(in crate::chat_ops) fn draw_events_list(&self, s: &mut Surface) -> bool {
        let Some(l) = self.events_list_layout() else {
            return false;
        };
        let list = self.events_list().unwrap();
        let tones = &self.appearance.tones;
        let hot = |r: Rect| self.pointer.is_some_and(|(x, y)| r.contains(x, y));
        s.shadow(l.frame, 12, 4, 14, tones.elev_pop);
        s.rounded(l.frame, 12, tones.surface_pop);
        s.border(l.frame, 12, 1, tones.line_subtle);
        let x = l.frame.x + 17;
        s.with_clip(l.view(), |s| {
            let face = Face::new(15, 650);
            let y = face.line_in(2400, l.head, 24);
            face.draw(s, x, y, web!("event.list"), INK);
            if let Some(r) = l.new {
                let on = hot(r);
                if on {
                    s.rounded(r, 7, tones.surface_hover);
                }
                if self.keyed(list.focus == Some(Item::New)) {
                    self.rail_ring(s, r, 7, 2, false);
                }
                let ink = if on { INK } else { BODY };
                stellarr_ui::icons::draw(s, "plus", r.x + 10, r.y + 8, 14, ink);
                let y = CREATE.line_in(2080, r.y, r.height);
                CREATE.draw(s, r.x + 30, y, web!("event.new"), ink);
            }
            if list.loading {
                for i in 0..2 {
                    let y = l.top + (i * WAITING) as i32 + 10;
                    s.rounded(Rect::new(x, y, PAGE.0, PAGE.1), 9, OVER);
                    s.rounded(Rect::new(x + 54, y + 10, 140, 8), 4, OVER);
                    s.rounded(Rect::new(x + 54, y + 30, 200, 7), 3, OVER);
                }
            } else if l.rows.is_empty() {
                let face = Face::new(13, 400);
                let y = line_at(face, l.top, 600, 2080);
                face.draw(s, x, y, web!("event.listEmpty"), DIM);
            }
            for row in &l.rows {
                let r = row.rect;
                let focused = self.keyed(list.focus == Some(Item::Row(row.at)));
                if focused || hot(r) {
                    s.rounded(r, 9, tones.surface_hover);
                }
                let y = r.y + (r.height as i32 - PAGE.1 as i32) / 2;
                self.paint_leaf(s, Rect::new(x, y, PAGE.0, PAGE.1), 21, &row.leaf, false);
                let y = line_at(NAME, l.down, row.name.0, 2240);
                NAME.draw(s, row.text, y, &row.name.1, INK);
                for (top, line) in &row.line {
                    let y = line_at(ABOUT, l.down, *top, 2000);
                    ABOUT.draw(s, row.text, y, line, DIM);
                }
                if let Some(mark) = row.mark {
                    let x = r.x + r.width as i32 - 10 - MARK.width(mark) as i32;
                    let y = MARK.line_in(1920, r.y, r.height);
                    MARK.draw(s, x, y, mark, MINT);
                }
                if focused {
                    self.rail_ring(s, r, 9, 2, false);
                }
            }
        });
        true
    }
    fn press_events_list(&mut self, item: Item) {
        if self.tools.busy {
            return;
        }
        match item {
            Item::New => {
                self.tools.page = None;
                self.tools.busy = true;
                self.tools.error.clear();
                let op = Request::Calendar(Calendar::Edit(None));
                self.action = Some(Action::Chat(self.active, Op::Agenda(op)));
            }
            Item::Row(i) => {
                if let Some(e) = self.events_list().and_then(|l| l.rows.get(i)).cloned() {
                    self.open_card_with(e)
                }
            }
        }
    }
    /// The keyboard goes to `item`, which scrolls into view.
    fn focus_events_item(&mut self, item: Item) {
        let Some(layout) = self.events_list_layout() else {
            return;
        };
        let Some(list) = self.events_list_mut() else {
            return;
        };
        list.focus = Some(item);
        let view = layout.view();
        let shown = match item {
            Item::New => layout.new,
            Item::Row(i) => {
                let row = layout.rows.iter().find(|row| row.at == i);
                row.map(|row| row.rect)
            }
        };
        if let Some(r) = shown {
            let over = r.y - view.y - 6;
            let under = r.y + r.height as i32 + 6 - view.y - view.height as i32;
            let delta = if over < 0 { over } else { under.max(0) };
            list.scroll = list
                .scroll
                .min(layout.limit)
                .saturating_add_signed(delta)
                .min(layout.limit);
        }
    }
    pub(in crate::chat_ops) fn events_list_event(&mut self, e: &Event) -> bool {
        let Some(layout) = self.events_list_layout() else {
            return false;
        };
        let pointer = self.pointer;
        let items = self.events_list_items();
        let list = self.events_list_mut().unwrap();
        let focus = list.focus;
        match e {
            Event::Move(x, y) => self.pointer = Some((*x, *y)),
            Event::Leave | Event::Blur => {
                list.down = None;
                self.pointer = None;
            }
            Event::Down => {
                // A press outside the list closes it, as the web's popover.
                if pointer.is_none_or(|(x, y)| !layout.frame.contains(x, y)) {
                    self.tools = Tools::default();
                    return true;
                }
                list.down = pointer.and_then(|(x, y)| layout.hit(x, y));
            }
            Event::Up => {
                let hit = pointer.and_then(|(x, y)| layout.hit(x, y));
                if let Some(item) = list.down.take().filter(|d| Some(*d) == hit) {
                    list.focus = Some(item);
                    self.press_events_list(item)
                }
            }
            Event::Scroll(d) => {
                list.scroll = list
                    .scroll
                    .min(layout.limit)
                    .saturating_add_signed((*d).clamp(-240, 240) as i32)
                    .min(layout.limit)
            }
            Event::Key(key @ (Key::Up | Key::Down)) if !items.is_empty() => {
                let back = *key == Key::Up;
                let at = focus.and_then(|f| items.iter().position(|s| *s == f));
                let n = items.len();
                let next = match (at, back) {
                    (None, false) => 0,
                    (None, true) => n - 1,
                    (Some(a), false) => (a + 1) % n,
                    (Some(a), true) => (a + n - 1) % n,
                };
                self.focus_events_item(items[next]);
            }
            Event::Key(Key::Enter | Key::Submit) => {
                if let Some(item) = focus {
                    self.press_events_list(item)
                }
            }
            Event::Text(v) if v == " " => {
                if let Some(item) = focus {
                    self.press_events_list(item)
                }
            }
            Event::Key(Key::Escape) => self.tools = Tools::default(),
            _ => {}
        }
        true
    }
}
/// The list, open while its events are read. `anchor` is the left edge and
/// top of the row it opens beside, or None for its place beside the channels.
pub(super) fn loading_list(t: &mut Tools, anchor: Option<(i32, i32)>) {
    t.show(web!("event.list"), "", vec![]);
    t.agenda = Some(Box::new(Sheet::list(List {
        loading: true,
        anchor,
        ..List::default()
    })));
}
/// Shows the events in the list, keeping its place, focus and scroll.
pub(super) fn show_list(t: &mut Tools, rows: Vec<Meeting>) {
    let mut list = t
        .agenda
        .take()
        .and_then(|s| s.list)
        .map(|b| *b)
        .unwrap_or_default();
    // Focus follows its event, wherever the new rows put it, and so does a
    // press.
    let [focused, pressed] = [list.focus, list.down].map(|item| match item {
        Some(Item::Row(i)) => list.rows.get(i).map(|e| e.id.clone()),
        _ => None,
    });
    list.rows = rows;
    list.loading = false;
    if let Some(id) = focused {
        list.focus = list.rows.iter().position(|e| e.id == id).map(Item::Row)
    }
    if let Some(id) = pressed {
        list.down = list.rows.iter().position(|e| e.id == id).map(Item::Row)
    }
    let error = std::mem::take(&mut t.error);
    t.show(web!("event.list"), "", vec![]);
    t.error = error;
    t.agenda = Some(Box::new(Sheet::list(list)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat_ops::event::tests::{at, meeting, running};
    use stellarr_client::chat_ops::agenda::events::Person;
    const SOON: &str = "2098-11-28T19:00:00Z";
    fn scene() -> ChatScene {
        sized(1280, 800)
    }
    fn sized(w: u32, h: u32) -> ChatScene {
        let mut c = ChatScene::connected(w, h, "S".into(), "Me".into(), vec!["general".into()]);
        c.shell.me_id = "me".into();
        c
    }
    fn press(c: &mut ChatScene, spot: Spot) {
        let spots = c.window_spots();
        let r = spots.iter().find(|(s, _)| *s == spot).unwrap().1;
        for e in [Event::Move(r.x + 3, r.y + 3), Event::Down, Event::Up] {
            c.event(e, 0);
        }
    }
    fn answer(c: &mut ChatScene, yes: bool) {
        let r = c.ask_answers().unwrap()[usize::from(yes)];
        for e in [Event::Move(r.x + 3, r.y + 3), Event::Down, Event::Up] {
            c.event(e, 0);
        }
    }
    fn offered(c: &ChatScene) -> Vec<Spot> {
        c.window_spots().into_iter().map(|(spot, _)| spot).collect()
    }
    fn opened(c: &mut ChatScene, e: Meeting) {
        c.open_event(e.id.clone());
        assert!(matches!(
            c.take_action(),
            Some(Action::Chat(_, Op::Agenda(Request::Calendar(Calendar::Get(id))))) if id == e.id
        ));
        c.chat_result(0, ResultView::Agenda(View::Meeting(Box::new(e))));
    }
    const ACT: Spot = Spot::Part(EventPart::Act);
    const MORE: Spot = Spot::Part(EventPart::More);
    #[test]
    fn signing_up_changes_the_card_in_place() {
        let mut c = scene();
        let mut e = meeting("e", SOON, None);
        opened(&mut c, e.clone());
        assert_eq!(
            offered(&c),
            [ACT],
            "only its creator or a manager may change it"
        );
        press(&mut c, ACT);
        let Some(Action::Chat(_, Op::Tagged(tag, op))) = c.take_action() else {
            panic!("the sign-up goes out")
        };
        assert!(matches!(*op, Op::Agenda(Request::Attend(id, _, true)) if id == "e"));
        (e.mine, e.revision, e.signed_up) = (Some("signed".into()), 2, 1);
        let view = ResultView::Agenda(View::Meeting(Box::new(e)));
        c.chat_result(0, ResultView::Tagged(tag, Box::new(view)));
        assert_eq!(c.window_event().unwrap().event.signed_up, 1);
        // The keyboard signs out again; a refusal stays on the card.
        c.event(Event::Key(Key::Enter), 0);
        let Some(Action::Chat(_, Op::Tagged(tag, op))) = c.take_action() else {
            panic!("signing out goes out")
        };
        assert!(matches!(*op, Op::Agenda(Request::Attend(_, _, false))));
        let tall = c.window_event().unwrap().height(420);
        let over = ResultView::Error(stellarr_client::chat_ops::agenda::events::OVER);
        c.chat_result(0, ResultView::Tagged(tag, Box::new(over)));
        assert!(c.window_event().unwrap().height(420) > tall);
        c.draw(&mut Surface::new(1280, 800));
        c.event(Event::Key(Key::Escape), 0);
        assert!(!c.tools.is_open());
    }
    #[test]
    fn its_creator_edits_and_cancels_from_the_menu() {
        let mut c = scene();
        let mut e = meeting("e", SOON, None);
        e.created_by = Some("me".into());
        e.description = Some("Koc i termos".into());
        opened(&mut c, e.clone());
        c.event(Event::Key(Key::Down), 0);
        assert_eq!(c.window().unwrap().focus, Some(MORE));
        c.event(Event::Key(Key::Enter), 0);
        assert!(c.shell.menu.is_some());
        // A refresh under it keeps the menu.
        (e.revision, e.signed_up) = (2, 4);
        c.hear_events(&View::Meeting(Box::new(e.clone())));
        assert_eq!(c.window_event().unwrap().event.signed_up, 4);
        c.event(Event::Key(Key::Down), 0);
        c.event(Event::Key(Key::Enter), 0);
        assert!(c.shell.menu.is_none());
        assert!(c.ask_answers().is_some());
        c.draw(&mut Surface::new(1280, 800));
        // No, which has the focus, then yes.
        c.event(Event::Key(Key::Enter), 0);
        assert!(c.ask_answers().is_none() && c.take_action().is_none());
        assert_eq!(offered(&c), [MORE, ACT]);
        press(&mut c, MORE);
        c.event(Event::Key(Key::Down), 0);
        c.event(Event::Key(Key::Enter), 0);
        answer(&mut c, true);
        assert!(matches!(
            c.take_action(),
            Some(Action::Chat(_, Op::Agenda(Request::Calendar(Calendar::Cancel(v)))))
                if v == Version::from(&e)
        ));
        let done = View::Changed("Odwołano wydarzenie", Request::Events);
        c.chat_result(0, ResultView::Agenda(done));
        assert!(c.take_action().is_none(), "the list does not replace it");
        let card = c.window_event().expect("the card stays");
        assert_eq!(phase(&card.event, at(SOON)), Phase::Cancelled);
        assert!(offered(&c).is_empty());
        // Edit opens the event sheet in its place.
        let mut c = scene();
        opened(&mut c, e);
        press(&mut c, MORE);
        c.event(Event::Key(Key::Enter), 0);
        assert!(matches!(
            c.take_action(),
            Some(Action::Chat(
                _,
                Op::Agenda(Request::Calendar(Calendar::Edit(Some(_))))
            ))
        ));
    }
    #[test]
    fn a_refused_cancel_says_so_under_the_question() {
        let mut c = scene();
        let mut e = meeting("e", SOON, None);
        e.created_by = Some("me".into());
        opened(&mut c, e);
        c.ask_event_cancel("e".into());
        answer(&mut c, true);
        assert!(c.take_action().is_some());
        c.event(Event::Key(Key::Escape), 0);
        assert!(c.tools.is_open(), "it waits for the answer");
        let gone = ResultView::Error(stellarr_client::chat_ops::agenda::events::OTHER);
        c.chat_result(0, gone);
        assert!(c.ask_answers().is_some() && !c.tools.error.is_empty());
        answer(&mut c, false);
        assert!(c.ask_answers().is_none());
        assert_eq!(offered(&c), [MORE, ACT]);
        assert!(c.tools.error.is_empty());
    }
    #[test]
    fn a_missing_event_says_it_is_gone() {
        let mut c = scene();
        c.open_event("e".into());
        c.take_action();
        assert!(c.draw_event_card(&mut Surface::new(800, 600)), "loading");
        c.chat_result(
            0,
            ResultView::Error(stellarr_client::chat_ops::agenda::events::GONE),
        );
        assert!(c.window_event().is_none());
        assert_eq!(offered(&c), [Spot::Close]);
        // Its button is a finger's, with the same room under it.
        let mouse = c.gone_layout().unwrap();
        c.pointer_coarse(true);
        let finger = c.gone_layout().unwrap();
        assert_eq!((mouse.close.height, finger.close.height), (36, 44));
        assert_eq!(finger.frame.height, mouse.frame.height + 8);
        c.event(Event::Key(Key::Down), 0);
        c.event(Event::Text(" ".into()), 0);
        assert!(!c.tools.is_open());
    }
    #[test]
    fn a_notice_from_another_server_switches_first() {
        let mut c = scene();
        c.servers(vec!["S".into(), "T".into()], 0);
        c.open_event_on(Some(1), "e".into());
        assert!(matches!(c.take_action(), Some(Action::Server(1))));
        assert_eq!(c.take_event_after_switch(), Some((1, "e".into())));
        c.open_event_on(Some(0), "e".into());
        assert!(matches!(
            c.take_action(),
            Some(Action::Chat(
                _,
                Op::Agenda(Request::Calendar(Calendar::Get(_)))
            ))
        ));
    }
    #[test]
    fn the_list_shows_coming_events_and_opens_their_cards() {
        let mut c = scene();
        c.open_events(None);
        assert!(matches!(
            c.take_action(),
            Some(Action::Chat(_, Op::Agenda(Request::Events)))
        ));
        assert!(
            c.draw_events_list(&mut Surface::new(1280, 800)),
            "loading rows"
        );
        let later = meeting("b", "2026-11-29T19:00:00Z", None);
        let mut soon = meeting("a", "2026-11-27T19:00:00Z", None);
        soon.mine = Some("signed".into());
        let gone = meeting("x", "2026-11-25T19:00:00Z", Some("2026-11-25T20:00:00Z"));
        c.chat_result(0, ResultView::Agenda(View::Events(vec![later, soon, gone])));
        let list = c.events_list_mut().unwrap();
        list.now = Some(at("2026-11-26T12:00:00Z"));
        assert_eq!(list.shown(), [1, 0], "soonest first, ended left out");
        assert!(
            !c.events_list_items().contains(&Item::New),
            "Nowe only for who may create"
        );
        c.event(Event::Key(Key::Down), 0);
        assert_eq!(c.events_list().unwrap().focus, Some(Item::Row(1)));
        c.draw(&mut Surface::new(1280, 800));
        c.event(Event::Key(Key::Enter), 0);
        assert_eq!(c.window_event().unwrap().event.id, "a");
        assert_eq!(
            c.tools.watch,
            Some(stellarr_client::live::Target::Meeting("a".into()))
        );
        // Empty, narrow, and with the right to create.
        let mut c = ChatScene::connected(600, 700, "S".into(), "Me".into(), vec!["g".into()]);
        c.composer_permissions(vec!["createEvents".into()]);
        c.open_events(None);
        c.take_action();
        c.chat_result(0, ResultView::Agenda(View::Events(vec![])));
        let l = c.events_list_layout().unwrap();
        assert!(l.rows.is_empty());
        // The whole width along the foot when narrow, over the drawer too.
        let foot = |l: &ListLayout| l.frame.y + l.frame.height as i32;
        assert_eq!((l.frame.x, l.frame.width, foot(&l)), (12, 576, 688));
        c.shell.drawer = true;
        let l = c.events_list_layout().unwrap();
        assert_eq!((l.frame.x, l.frame.width, foot(&l)), (12, 576, 688));
        assert_eq!(c.events_list_items(), [Item::New]);
        c.event(Event::Key(Key::Down), 0);
        c.event(Event::Key(Key::Enter), 0);
        assert!(matches!(
            c.take_action(),
            Some(Action::Chat(
                _,
                Op::Agenda(Request::Calendar(Calendar::Edit(None)))
            ))
        ));
    }
    #[test]
    fn a_refresh_keeps_the_list_focus() {
        use stellarr_client::live::{Changes, Page, Target};
        let channels = ["general".to_string()];
        let mut c = scene();
        c.open_events(None);
        c.take_action();
        let a = meeting("a", "2026-11-27T19:00:00Z", None);
        let b = meeting("b", "2026-11-29T19:00:00Z", None);
        c.chat_result(
            0,
            ResultView::Agenda(View::Events(vec![a.clone(), b.clone()])),
        );
        c.events_list_mut().unwrap().now = Some(at("2026-11-26T12:00:00Z"));
        c.event(Event::Key(Key::Down), 0);
        c.event(Event::Key(Key::Down), 0);
        assert_eq!(c.events_list().unwrap().focus, Some(Item::Row(1)));
        c.invalidate(Changes {
            events: true,
            ..Default::default()
        });
        let r = c.reads("me", "S", &channels, false).into_iter();
        let r = { r }.find(|r| r.target == Target::Events).unwrap();
        let new = meeting("c", "2026-11-28T19:00:00Z", None);
        c.refreshed(
            &channels,
            r,
            Ok(Page::Agenda(View::Events(vec![b, new, a]))),
        );
        let list = c.events_list().unwrap();
        assert_eq!(list.rows.len(), 3);
        assert_eq!(list.focus, Some(Item::Row(0)), "still on event b");
    }
    #[test]
    fn an_event_held_while_an_earlier_one_comes_in_opens_neither() {
        let mut c = scene();
        c.open_events(None);
        c.take_action();
        let a = meeting("a", "2026-11-28T19:00:00Z", None);
        c.chat_result(0, ResultView::Agenda(View::Events(vec![a.clone()])));
        c.events_list_mut().unwrap().now = Some(at("2026-11-26T12:00:00Z"));
        let r = c.events_list_layout().unwrap().rows[0].rect;
        for e in [Event::Move(r.x + 30, r.y + 10), Event::Down] {
            c.event(e, 0);
        }
        let new = meeting("b", "2026-11-27T19:00:00Z", None);
        show_list(&mut c.tools, vec![new, a]);
        let first = &c.events_list_layout().unwrap().rows[0];
        assert_eq!((first.at, first.rect), (0, r));
        c.event(Event::Up, 0);
        assert!(c.window_event().is_none() && c.events_list().is_some());
    }
    #[test]
    fn a_loading_card_still_closes_with_escape() {
        let mut c = scene();
        c.open_event("e".into());
        assert!(c.tools.busy);
        c.event(Event::Key(Key::Escape), 0);
        assert!(!c.tools.is_open());
        c.open_events(None);
        assert!(c.tools.busy);
        c.event(Event::Key(Key::Escape), 0);
        assert!(!c.tools.is_open());
        c.open_notifications();
        assert!(c.tools.busy);
        c.event(Event::Move(5, 5), 0);
        c.event(Event::Key(Key::Escape), 0);
        assert!(!c.tools.is_open(), "the loading inbox closes too");
    }
    #[test]
    #[ignore = "writes preview images"]
    fn preview_event_cards() {
        let Some(dir) = std::env::var_os("STELLARR_PREVIEW_DIR") else {
            return;
        };
        let mut e = meeting("e", SOON, Some("2098-11-28T21:00:00Z"));
        e.created_by = Some("me".into());
        e.repeat = "weekly".into();
        e.seats = Some(10);
        e.signed_up = 3;
        e.mine = Some("signed".into());
        e.description =
            Some("Gramy w planszówki. Weź coś do picia, przekąski są na miejscu.".into());
        e.faces = ["u1", "u2", "u3"]
            .map(|id| Person {
                id: id.into(),
                display_name: id.into(),
            })
            .into();
        for (name, w, h, layer) in [
            ("card-1280", 1280, 800, 0),
            ("card-menu-420", 420, 700, 1),
            ("card-confirm-680", 680, 700, 2),
            ("card-gone-420", 420, 700, 3),
        ] {
            let mut c = sized(w, h);
            if layer == 3 {
                c.open_event("e".into());
                c.take_action();
                c.chat_result(
                    0,
                    ResultView::Error(stellarr_client::chat_ops::agenda::events::GONE),
                );
            } else {
                opened(&mut c, e.clone());
            }
            if layer == 1 {
                press(&mut c, MORE);
            }
            if layer == 2 {
                c.ask_event_cancel("e".into());
                answer(&mut c, true);
                let gone = ResultView::Error(stellarr_client::chat_ops::agenda::events::OTHER);
                c.chat_result(0, gone);
            }
            let mut s = Surface::new(w, h);
            c.draw(&mut s);
            write(&dir, name, &s);
        }
        let live = Meeting {
            created_by: e.created_by.clone(),
            faces: e.faces.clone(),
            ..running(3)
        };
        let mut c = sized(680, 700);
        c.voice = Some(stellarr_client::voice::fixture());
        opened(&mut c, live.clone());
        let mut s = Surface::new(680, 700);
        c.draw(&mut s);
        write(&dir, "card-live-680", &s);
        let mut c = scene();
        c.open_events(None);
        c.take_action();
        let mut live = running(0);
        live.name = "Wieczór gier".into();
        c.chat_result(0, ResultView::Agenda(View::Events(vec![e.clone(), live])));
        c.events_list_mut().unwrap().now = Some(at("2026-11-26T12:00:00Z"));
        let mut s = Surface::new(1280, 800);
        c.draw(&mut s);
        write(&dir, "events-list-1280", &s);
    }
    fn write(dir: &std::ffi::OsStr, name: &str, s: &Surface) {
        use std::io::Write;
        let (w, h) = (s.width(), s.height());
        let path = std::path::Path::new(dir).join(format!("{name}.ppm"));
        let mut out = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
        write!(out, "P6\n{w} {h}\n255\n").unwrap();
        for p in s.pixels().as_chunks::<4>().0 {
            out.write_all(&p[..3]).unwrap()
        }
    }
}
