//! A server event as the web's `EventCard` shows it: the date on a calendar
//! leaf, its name, when and where, and one button that says what pressing it
//! does. The card is laid out from a corner and a width, so the message
//! announcing an event, a thread and the window over the room draw and press
//! the same one. The scene holds the newest copy of every event it hears of,
//! and each card on screen shows that one.
use super::*;
use crate::controls::{Button, Look};
use std::collections::HashMap;
use stellarr_client::{
    chat_ops::agenda::{
        self as wire, Meeting,
        clock::{self, TimeZone, Timestamp},
        events::{self as api, Action as Calendar, Version},
    },
    live::Heard,
};
use stellarr_ui::text::{Face, LineBox};
mod access;
mod paint;
#[cfg(test)]
pub(super) mod tests;
pub(super) mod words;
pub(super) use words::*;

/// `.card`: 420 px wide at most and 4 px under what is over it, with a one
/// pixel border and 16 px of padding.
const CARD: u32 = 420;
pub(super) const OVER_CARD: u32 = 4;
const PAD: i32 = 16;
/// `.leaf`: how wide it is, and the gap between it, the words and the dots.
const LEAF: u32 = 52;
const GAP: i32 = 14;
/// `.more`: 30 px, 6 px into the padding.
const MORE: u32 = 30;
/// `--av-xs`, each face 6 px over the one before it.
const FACE: u32 = 24;
const STEP: i32 = 18;
const SHOWN: usize = 3;
/// `.pill` and `.where svg`.
const PILL: u32 = 22;
const ICON: u32 = 14;
/// `.buttons > *`, and a finger's `--ui-button-min-height`.
const BUTTON: (u32, u32) = (34, 44);
const FOOT_GAP: u32 = 10;
/// How many lines of the description show.
const LINES: usize = 4;

const NAME: Face = Face::new(16, 650);
/// `.livePill` and `.endedPill`.
const LABEL: Face = Face::new(11, 650).and_a_half();
const WORDS: Face = Face::new(13, 400);
const ABOUT: Face = Face::new(13, 400).and_a_half();
const PROBLEM: Face = Face::new(12, 400).and_a_half();
/// `.buttons > *`.
const ACTION: Face = Face::new(13, 600).and_a_half();

/// What takes the pointer or the keyboard on a card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    /// The place, where it is a web address.
    Link,
    /// The three dots of whoever may change it.
    More,
    /// The one button.
    Act,
}

/// Where a card is drawn: its top left corner with the gap over it, the
/// width it may take, the pointer while nothing lies over the card, whether
/// it is held down, and the part the keyboard is on.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Place {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub pointer: Option<(i32, i32)>,
    pub down: bool,
    pub focus: Option<Part>,
}

/// Which card is meant: one message's in the channel or in the open thread,
/// or the one over the room.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Home {
    Channel(String),
    Thread(String),
    Window,
}

/// What a card on screen shows, and what became of its button.
#[derive(Debug)]
pub(crate) struct Card {
    pub(super) event: Meeting,
    /// The scene has this copy.
    known: bool,
    /// The time the card is read at, moved on when the event starts or ends.
    now: Timestamp,
    zone: TimeZone,
    /// Its voice channel's name and how many are on it, when the reader has
    /// that channel.
    room: Option<(String, u64)>,
    /// How many hold a seat and are not on the running event's channel.
    absent: Option<u64>,
    /// The reader made it, or manages events here.
    manage: bool,
    pub(super) busy: bool,
    /// Why the last press was refused, before translation.
    problem: Option<&'static str>,
    /// A finger is the pointer, so what it presses is taller.
    coarse: bool,
}
/// What the scene knows beside a card's own copy.
struct Facts {
    event: Option<Meeting>,
    room: Option<(String, u64)>,
    absent: Option<u64>,
    manage: bool,
}

impl Card {
    pub(super) fn new(event: Meeting, now: Timestamp) -> Self {
        Self {
            event: event.held(),
            known: false,
            now,
            zone: clock::zone(),
            room: None,
            absent: None,
            manage: false,
            busy: false,
            problem: None,
            coarse: false,
        }
    }
    /// Takes in a copy an answer brought.
    pub(super) fn hear(&mut self, event: &Meeting) {
        self.event.merge(event);
        self.known = false;
    }
    fn phase(&self) -> Phase {
        phase(&self.event, self.now)
    }
    fn place_name(&self) -> &str {
        match (&self.event.place.channel_id, &self.room) {
            (Some(_), room) => room.as_ref().map_or("", |(name, _)| name),
            (None, _) => self.event.place.text.as_deref().unwrap_or_default(),
        }
    }
    /// The button, if there is one: what it says and how it looks.
    fn button(&self) -> Option<(String, Act)> {
        let words = |text: &str, act| Some((text.to_owned(), act));
        match deed(&self.event, self.now) {
            Deed::SignUp => words(web!("event.signUp"), Act::Look(Look::Primary)),
            Deed::SignedUp => words(web!("event.signedUpButton"), Act::Signed),
            Deed::JoinWaitlist => words(web!("event.joinWaitlist"), Act::Look(Look::Plain)),
            Deed::OnWaitlist => words(web!("event.onWaitlist"), Act::Waiting),
            Deed::Join(_) => {
                let (channel, _) = self.room.as_ref()?;
                let label = tr_fmt!(
                    "Dołącz do {channel}",
                    "Join {channel}",
                    "{channel} beitreten"
                );
                Some((label, Act::Look(Look::Primary)))
            }
            Deed::None => None,
        }
    }
    /// How it looks, but for the words of a copy already compared.
    fn look(&self) -> (u64, Option<u64>, Phase, bool, bool) {
        let e = &self.event;
        let own = e.mine_revision;
        (e.revision, own, self.phase(), self.manage, self.coarse)
    }
    /// Takes in what the scene knows at `now`. True when the card looks
    /// different for it.
    fn sync(&mut self, facts: Facts, now: Timestamp, coarse: bool) -> bool {
        let was = self.look();
        if let Some(event) = facts.event {
            self.event = event;
        }
        (self.now, self.manage, self.coarse) = (now, facts.manage, coarse);
        let around = self.room != facts.room || self.absent != facts.absent;
        (self.room, self.absent) = (facts.room, facts.absent);
        around || was != self.look()
    }
    /// When the event starts or ends next.
    fn due(&self) -> Option<i64> {
        let e = &self.event;
        let at = match self.phase() {
            Phase::Upcoming => Some(&e.starts_at),
            Phase::Live => e.ends_at.as_ref(),
            Phase::Ended | Phase::Cancelled => None,
        };
        Some(clock::parse(at?)?.as_millisecond())
    }
}

/// How the button looks beside the shared buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Look(Look),
    /// `.signed`: flat, with a check, in the colour of what goes on.
    Signed,
    /// A pressed toggle: an outline and nothing in it.
    Waiting,
}

/// Lines of one face from a point: across in pixels, down in hundredths.
struct Lines {
    x: i32,
    top: u32,
    text: Vec<String>,
}
/// A card laid out from its top left corner. Heights add up in hundredths
/// of a pixel, as the browser's do, and land on whole ones when drawn.
struct Layout {
    card: Rect,
    phase: Phase,
    leaf: Rect,
    /// The weekday's box, over the day's.
    band: u32,
    date: (String, String),
    name: Lines,
    pill: Option<(Rect, &'static str)>,
    when: Lines,
    icon: Rect,
    place: Lines,
    link: Option<Rect>,
    more: Option<Rect>,
    about: Lines,
    foot: Option<Foot>,
    problem: Lines,
    height: u32,
    /// What it is taller than that, or lower, in 1/64 px.
    rest: i32,
}
/// What stands under the line: faces, how many are coming, the button.
struct Foot {
    line: i32,
    faces: Rect,
    status: Lines,
    button: Option<(Rect, String, Act)>,
}
/// The nearest whole pixel, a half going down: the browser keeps lengths in
/// 64ths and cuts what is left, so its sums lie a little under these.
pub(super) const fn px(hundredths: u32) -> i32 {
    (hundredths as i32 + 49) / 100
}
/// The line of `face`, `line` hundredths tall, that starts `top` hundredths
/// under `y`. A half goes down here too, see [px].
pub(super) const fn line_at(face: Face, y: i32, top: u32, line: u32) -> LineBox {
    face.line_below(line, y, top as i32 - 1)
}
fn lines(face: Face, text: &str, w: u32) -> Vec<String> {
    face.wrap(text, w.max(1)).map(str::to_owned).collect()
}
/// `.when` and `.status`, which have no `overflow-wrap`.
fn whole(text: &str, w: u32) -> Vec<String> {
    WORDS.wrap_words(text, w).map(str::to_owned).collect()
}
/// `.description`: its own line breaks kept, four lines at most.
fn about(text: &str, w: u32) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for line in text.lines() {
        let words = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if words.is_empty() {
            out.push(words)
        } else {
            out.extend(lines(ABOUT, &words, w))
        }
        if out.len() > LINES {
            out.truncate(LINES);
            let last = format!("{}…", out[LINES - 1].trim_end());
            out[LINES - 1] = shell::ellipsize_face(&last, ABOUT, w);
            break;
        }
    }
    out
}
/// How wide a button is as wide as its words.
fn button_width(label: &str, act: Act) -> u32 {
    let room = crate::controls::Place::Room;
    match act {
        Act::Look(look) => room.width(&Button::new(look, label).face(ACTION)),
        Act::Waiting => ACTION.width(label) + 38,
        Act::Signed => 15 + 6 + ACTION.width(label) + 38,
    }
}

fn layout(c: &Card, w: u32) -> Layout {
    let e = &c.event;
    let w = w.min(CARD);
    let left = 1 + PAD;
    let inner = w.saturating_sub(2 * left as u32);
    let right = left + inner as i32;
    let phase = c.phase();
    let over = matches!(phase, Phase::Ended | Phase::Cancelled);
    let top = 100 * (OVER_CARD + 1 + PAD as u32);

    // The weekday's 10.5 px at 1.6 in 5 px of padding, the day's 21 in 13.
    let band = 100 + 1680 + 500;
    let tall = band + 3400 + 100;
    let leaf = Rect::new(left, px(top), LEAF, (px(top + tall) - px(top)) as u32);
    let more = (c.manage && !over).then(|| {
        let x = right + 6 - MORE as i32;
        Rect::new(x, px(top) - 4, MORE, MORE)
    });
    let x = left + LEAF as i32 + GAP;
    let end = more.map_or(right, |r| r.x - GAP);
    let wide = (end - x).max(1) as u32;

    let mut y = top;
    let mut name = Lines {
        x,
        top: y,
        text: lines(NAME, &e.name, wide),
    };
    let said = match phase {
        Phase::Upcoming => None,
        Phase::Live => Some(web!("event.live")),
        Phase::Ended => Some(web!("event.ended")),
        Phase::Cancelled => Some(web!("event.cancelled")),
    };
    let named = 2080 * name.text.len() as u32;
    let pill = said.map(|label| {
        let dot = if phase == Phase::Live { 12 } else { 0 };
        let size = LABEL.width(label) + 16 + dot;
        let long = NAME.width(&e.name) + 8;
        // The name and the pill wrap as two items 8 px apart.
        let at = if long + size <= wide {
            name.top += (2200 - named) / 2;
            y += 2200;
            (x + long as i32, px(y - 2200))
        } else {
            y += named + 800 + 2200;
            (x, px(y - 2200))
        };
        (Rect::new(at.0, at.1, size, PILL), label)
    });
    if pill.is_none() {
        y += named;
    }
    y += 400;
    let present = c.room.as_ref().map(|(_, n)| *n);
    let when = Lines {
        x,
        top: y,
        text: whole(&when(e, c.now, &c.zone, present), wide),
    };
    y += 2080 * when.text.len() as u32 + 400;
    let place = c.place_name().trim();
    let place = Lines {
        x: x + ICON as i32 + 6,
        top: y,
        text: if place.is_empty() {
            vec![]
        } else {
            lines(WORDS, place, wide.saturating_sub(ICON + 6))
        },
    };
    let tall_place = (2080 * place.text.len() as u32).max(100 * ICON);
    let icon = Rect::new(x, px(y + tall_place / 2 - 50 * ICON), ICON, ICON);
    let link = place_link(e).map(|_| {
        let widest = place.text.iter().map(|line| WORDS.width(line)).max();
        let bottom = px(y + tall_place);
        Rect::new(place.x, px(y), widest.unwrap_or(0), (bottom - px(y)) as u32)
    });
    y = (y + tall_place).max(top + tall) + 1200;

    let mut said = Lines {
        x: left,
        top: y,
        text: vec![],
    };
    if let Some(text) = e.description.as_deref().filter(|d| !d.trim().is_empty())
        && phase != Phase::Live
    {
        said.text = about(text, inner);
        y += 2025 * said.text.len() as u32 + 1200;
    }

    let foot = (phase != Phase::Cancelled).then(|| {
        let end = w as i32 - 1 - 12;
        let room = (end - left).max(1) as u32;
        let count = e.faces.len().min(SHOWN) as u32;
        let faces = if count == 0 {
            0
        } else {
            STEP as u32 * count + 6
        };
        let words = left + if faces == 0 { 0 } else { faces + FOOT_GAP } as i32;
        let tall = if c.coarse { BUTTON.1 } else { BUTTON.0 };
        let button = c.button().map(|(label, act)| {
            let size = button_width(&label, act).min(room);
            (size, label, act)
        });
        let size = button.as_ref().map_or(0, |(size, ..)| *size);
        // The count takes what the faces and the button leave of the line,
        // so only those two can push the button under it.
        let beside = (words - left) as u32 + FOOT_GAP + size <= room;
        let taken = if beside { size + FOOT_GAP } else { 0 };
        let wide = (end - words) as u32 - taken.min((end - words) as u32);
        let status = whole(&status(e, c.now, c.absent), wide.max(40));
        let said = 2080 * status.len() as u32;
        let first = said
            .max(if faces == 0 { 0 } else { 100 * FACE })
            .max(if beside && size > 0 { 100 * tall } else { 0 });
        let line = px(y);
        y += 100 + 1000;
        // `min-height: 55px`, with the line and the padding in it.
        let first = if beside { first.max(3400) } else { first };
        let middle = |h: u32| y + (first - h.min(first)) / 2;
        let foot = Foot {
            line,
            faces: Rect::new(left, px(middle(100 * FACE)), faces, FACE),
            status: Lines {
                x: words,
                top: middle(said),
                text: status,
            },
            button: button.map(|(size, label, act)| {
                let top = if beside {
                    middle(100 * tall)
                } else {
                    y + first + 100 * FOOT_GAP
                };
                (
                    Rect::new(end - size as i32, px(top), size, tall),
                    label,
                    act,
                )
            }),
        };
        y += first;
        if !beside {
            y += 100 * (FOOT_GAP + tall);
        }
        y += 1000;
        foot
    });
    let mut problem = Lines {
        x: left,
        top: y,
        text: vec![],
    };
    if let Some(words) = c.problem {
        problem.text = lines(PROBLEM, language::worker_message(words), inner);
        y += 2000 * problem.text.len() as u32 + 1000;
    }
    let height = px(y + 100) as u32;
    let over = (y + 100) as i32 - 100 * height as i32;
    Layout {
        card: Rect::new(0, OVER_CARD as i32, w, height - OVER_CARD),
        phase,
        leaf,
        band,
        date: leaf_words(e, &c.zone),
        name,
        pill,
        when,
        icon,
        place,
        link,
        more,
        about: said,
        foot,
        problem,
        height,
        rest: over * 64 / 100,
    }
}
fn leaf_words(e: &Meeting, zone: &TimeZone) -> (String, String) {
    words::leaf(&e.starts_at, zone)
}
impl Layout {
    /// Every part from the card's corner in the order a reader finds them.
    fn parts(&self) -> impl Iterator<Item = (Part, Rect)> {
        let act = self.foot.as_ref().and_then(|f| f.button.as_ref());
        [
            (Part::Link, self.link),
            (Part::More, self.more),
            (Part::Act, act.map(|(r, ..)| *r)),
        ]
        .into_iter()
        .filter_map(|(part, r)| Some((part, r?)))
    }
}
impl Card {
    /// The card with the gap over it, in a column `w` wide.
    pub(super) fn height(&self, w: u32) -> u32 {
        layout(self, w).height
    }
    /// The parts of a card drawn at `(x, y)` that can be pressed, in the
    /// order a reader finds them.
    pub(super) fn parts(&self, (x, y): (i32, i32), w: u32) -> Vec<(Part, Rect)> {
        layout(self, w)
            .parts()
            .filter(|(part, _)| *part != Part::Act || !self.busy)
            .map(|(part, r)| (part, moved(r, x, y)))
            .collect()
    }
}
pub(super) fn moved(r: Rect, x: i32, y: i32) -> Rect {
    Rect::new(r.x + x, r.y + y, r.width, r.height)
}

impl Row {
    /// Gives a message announcing an event its card, or its card the copy a
    /// newer message carries.
    pub(crate) fn follow_event(&mut self) {
        let event = self.wire().and_then(|m| m.event.as_deref()).cloned();
        match (event, self.event_card.as_deref_mut()) {
            (None, _) => self.event_card = None,
            (Some(event), None) => {
                self.event_card = Some(Box::new(Card::new(event, Timestamp::now())))
            }
            (Some(event), Some(card)) => {
                if card.event.id != event.id {
                    *card = Card::new(event, card.now);
                } else if card.event.merge(&event) {
                    card.known = false;
                }
            }
        }
    }
    /// Carries over what an older copy of the message had on its card.
    pub(crate) fn keep_event(&mut self, old: Card) {
        if let Some(new) = self.event_card.as_deref_mut() {
            let mut event = old.event;
            event.merge(&new.event);
            *new = Card {
                event,
                known: false,
                ..old
            };
        }
    }
    /// The card with the gap over it, in a column `w` wide; 0 without one.
    pub(crate) fn event_height(&self, w: u32) -> u32 {
        self.event_card.as_ref().map_or(0, |c| c.height(w))
    }
    /// What it is over that, in 1/64 px.
    pub(crate) fn event_rest(&self, w: u32) -> i32 {
        self.event_card.as_ref().map_or(0, |c| layout(c, w).rest)
    }
    /// The parts of a card drawn at `at` that can be pressed.
    pub(crate) fn event_parts(&self, at: (i32, i32), w: u32) -> Vec<(Part, Rect)> {
        let card = self.event_card.as_ref();
        card.map_or(vec![], |c| c.parts(at, w))
    }
    /// "Wydarzenie", beside the author of an announcement.
    pub(crate) fn event_tag(&self) -> Option<&'static str> {
        self.event_card.as_ref().map(|_| web!("event.tag"))
    }
}

/// Which sign-ups a list of who holds a seat answers for, as the web keys
/// its read: the event's date and how many signed up.
#[derive(Debug)]
struct Seats {
    occurrence: String,
    signed: u64,
    /// None until they are read.
    ids: Option<Vec<String>>,
}
/// What a tagged answer settles.
enum Ask {
    /// Who holds a seat on this event.
    Seats(String),
    /// A sign-up, or its end, pressed on this card.
    Attend(Home),
}
/// The events this client has heard of, and what their cards wait for.
#[derive(Default)]
pub(crate) struct Meetings {
    known: HashMap<String, Meeting>,
    seats: HashMap<String, Seats>,
    asks: Vec<(u64, Ask)>,
    /// When a card on screen has to be read again, on the window's clock.
    due: Option<u64>,
}
impl Meetings {
    /// The newest copy of event `id`.
    pub(crate) fn get(&self, id: &str) -> Option<&Meeting> {
        self.known.get(id)
    }
    /// Takes in a copy from a list, a message, an answer or the hub.
    fn hear(&mut self, event: &Meeting) {
        match self.known.get_mut(&event.id) {
            Some(known) => {
                known.merge(event);
            }
            None => {
                self.known.insert(event.id.clone(), event.clone().held());
            }
        }
    }
    fn place(&mut self, change: &wire::Signup) {
        if let Some(known) = self.known.get_mut(&change.event_id) {
            known.place(change);
        }
    }
    /// Those who hold a seat on `e`, once they were read for the sign-ups
    /// it has now.
    fn seated(&self, e: &Meeting) -> Option<&[String]> {
        let held = self.seats.get(&e.id)?;
        (held.occurrence == e.occurrence_id && held.signed == e.signed_up)
            .then_some(held.ids.as_deref())?
    }
}

impl ChatScene {
    /// What the hub says of an event, of the reader's place in it, of a
    /// command the reader gave or of a bot the reader called.
    pub fn hear(&mut self, heard: Heard) {
        match heard {
            Heard::Event(event) => self.meetings.hear(&event),
            Heard::Signup(change) => self.meetings.place(&change),
            Heard::Command(end) => return self.command_ended(end),
            Heard::Unanswered(end) => return self.call_ended(end),
        }
        self.sync_events();
    }
    /// Takes in the events an answer carries, whatever asked for them.
    pub(super) fn hear_events(&mut self, view: &wire::View) {
        match view {
            wire::View::Events(rows) => rows.iter().for_each(|e| self.meetings.hear(e)),
            wire::View::Meeting(event) => self.meetings.hear(event),
            _ => return,
        }
        self.sync_events();
    }
    /// The voice channel's place in the rail, its name and how many are on
    /// it, when the reader has it.
    pub(super) fn voice_room(&self, id: &str) -> Option<(usize, String, u64)> {
        let v = self.voice.as_ref()?;
        let i = v.rooms.iter().position(|r| r.id == id)?;
        let present = v.members.get(id).map_or(0, |m| m.len() as u64);
        Some((i, v.rooms[i].name.clone(), present))
    }
    /// The event was cancelled here; the hub says so too, with the rest.
    pub(super) fn event_cancelled(&mut self, id: &str) {
        if let Some(e) = self.meetings.known.get_mut(id) {
            e.state = "cancelled".into();
        }
        self.sync_events();
    }
    /// Whether event `id` can still be changed and cancelled by this reader.
    pub(crate) fn manages_event(&self, id: &str) -> bool {
        self.meetings.get(id).is_some_and(|e| {
            matches!(phase(e, Timestamp::now()), Phase::Upcoming | Phase::Live)
                && self.may_manage(e)
        })
    }
    /// Its voice channel's name, or its place in words.
    pub(super) fn event_place_name(&self, e: &Meeting) -> String {
        match &e.place.channel_id {
            Some(id) => self.voice_room(id).map(|(_, name, _)| name),
            None => e.place.text.clone(),
        }
        .unwrap_or_default()
    }
    /// Its creator and whoever manages events may change and cancel it.
    fn may_manage(&self, e: &Meeting) -> bool {
        e.created_by.as_deref() == Some(self.shell.me_id.as_str()) && !self.shell.me_id.is_empty()
            || self.suggestions.allowed("manageEvents")
            || self.suggestions.allowed("manageServer")
    }
    /// How many who hold a seat are not on a running voice event's channel.
    fn signed_absent(&self, e: &Meeting, now: Timestamp) -> Option<u64> {
        let channel = e.place.channel_id.as_ref()?;
        let seated = self.meetings.seated(e)?;
        if phase(e, now) != Phase::Live {
            return None;
        }
        let present = self.voice.as_ref().and_then(|v| v.members.get(channel));
        let here = |id: &String| present.is_some_and(|m| m.iter().any(|p| p.user_id == *id));
        Some(seated.iter().filter(|id| !here(id)).count() as u64)
    }
    fn facts(&self, c: &Card, now: Timestamp) -> Facts {
        let held = self.meetings.known.get(&c.event.id);
        let newest = held.unwrap_or(&c.event);
        Facts {
            room: (newest.place.channel_id.as_deref())
                .and_then(|id| self.voice_room(id))
                .map(|(_, name, present)| (name, present)),
            absent: self.signed_absent(newest, now),
            manage: self.may_manage(newest),
            event: held.filter(|held| **held != c.event).cloned(),
        }
    }
    /// Reads the cards of the open channel, the open thread and the window
    /// over them at the time it is.
    pub(super) fn sync_events(&mut self) -> bool {
        self.events_at(None, Timestamp::now())
    }
    /// The same on the window's clock; true when a card says something else.
    pub(crate) fn event_tick(&mut self, now: u64) -> bool {
        self.events_at(Some(now), Timestamp::now())
    }
    fn events_at(&mut self, clock: Option<u64>, at: Timestamp) -> bool {
        // The copies messages came with are heard before any card is read.
        let rows = self.rooms.get(self.active).map(|r| &r.messages);
        let new: Vec<Meeting> = (rows.into_iter().flatten())
            .chain(self.panel.thread_rows())
            .filter_map(|row| row.event_card.as_deref())
            .chain(self.window_event())
            .filter(|c| !c.known)
            .map(|c| c.event.clone())
            .collect();
        new.iter().for_each(|e| self.meetings.hear(e));

        let coarse = self.shell.coarse;
        let (column, style) = (self.geometry.column(), self.appearance.style);
        let mut due = None::<i64>;
        let mut soonest = |c: &Card| due = [due, c.due()].into_iter().flatten().min();
        let room = self.active;
        let mut changed = false;
        for i in 0..self.rooms.get(room).map_or(0, |r| r.messages.len()) {
            let Some(card) = self.rooms[room].messages[i].event_card.as_deref() else {
                continue;
            };
            let facts = self.facts(card, at);
            let held = &mut self.rooms[room];
            let row = &mut held.messages[i];
            let card = row.event_card.as_deref_mut().unwrap();
            card.known = true;
            let moved = card.sync(facts, at, coarse);
            soonest(card);
            if moved {
                held.timeline.set_height(i, row.height(column, style));
                changed = true;
            }
        }
        let mut thread = false;
        for n in 0..self.panel.thread_rows().len() {
            let row = self.panel.thread_row(n);
            let Some(card) = row.and_then(|row| row.event_card.as_deref()) else {
                continue;
            };
            let facts = self.facts(card, at);
            let card = self.panel.thread_event_mut(n).unwrap();
            card.known = true;
            thread |= card.sync(facts, at, coarse);
            soonest(card);
        }
        let mut window = false;
        if let Some(facts) = self.window_event().map(|c| self.facts(c, at)) {
            let card = self.window_event_mut().unwrap();
            card.known = true;
            window = card.sync(facts, at, coarse);
            soonest(card);
        }
        if thread {
            self.reflow_thread();
        }
        if changed {
            self.refresh();
        }
        if let Some(now) = clock {
            let ms = |due: i64| (due - at.as_millisecond()).max(0) as u64;
            self.meetings.due = due.map(|due| now + ms(due));
        }
        changed || thread || window
    }
    /// When an event on screen starts or ends.
    pub(crate) fn event_deadline(&self) -> Option<u64> {
        self.meetings.due
    }
    /// Asks who holds a seat on a running voice event on screen, once for
    /// each change of its sign-ups and once no other request waits.
    pub(crate) fn flush_events(&mut self) {
        let wanted = |c: &&Card| {
            let held = self.meetings.seats.get(&c.event.id);
            c.phase() == Phase::Live
                && c.event.place.channel_id.is_some()
                && !held.is_some_and(|held| {
                    held.occurrence == c.event.occurrence_id && held.signed == c.event.signed_up
                })
        };
        let shown = self.rooms.get(self.active).into_iter().flat_map(|room| {
            let shown = room.timeline.visible();
            room.messages[shown].iter()
        });
        let card = (shown.chain(self.panel.visible_thread_rows()))
            .filter_map(|row| row.event_card.as_deref())
            .chain(self.window_event())
            .find(wanted);
        let Some(e) = card.map(|c| &c.event) else {
            return;
        };
        let (id, version) = (e.id.clone(), Version::from(e));
        let seats = Seats {
            occurrence: e.occurrence_id.clone(),
            signed: e.signed_up,
            ids: None,
        };
        self.meetings.seats.insert(id.clone(), seats);
        let op = wire::Request::Calendar(Calendar::People(version, None));
        self.event_ask(Ask::Seats(id), op);
    }
    fn event_ask(&mut self, ask: Ask, request: wire::Request) {
        let tag = self.next_tag();
        self.meetings.asks.push((tag, ask));
        let op = Op::Tagged(tag, Box::new(Op::Agenda(request)));
        self.action = Some(Action::Chat(self.active, op));
    }
    /// The answer to a sign-up or to who holds a seat; one under another
    /// number is handed back.
    pub(crate) fn event_answer(&mut self, tag: u64, view: ResultView) -> Option<ResultView> {
        let Some(n) = self.meetings.asks.iter().position(|(t, _)| *t == tag) else {
            return Some(view);
        };
        match (self.meetings.asks.swap_remove(n).1, view) {
            (Ask::Seats(id), ResultView::Agenda(wire::View::People(page))) => {
                if let Some(seats) = self.meetings.seats.get_mut(&id) {
                    let signed = page.people.into_iter().filter(|p| p.state == "signed");
                    seats.ids = Some(signed.map(|p| p.user.id).collect());
                }
            }
            // Not asked for again until the sign-ups change.
            (Ask::Seats(_), _) => {}
            (Ask::Attend(home), view) => {
                let problem = match &view {
                    ResultView::Agenda(view) => {
                        self.hear_events(view);
                        None
                    }
                    ResultView::Error(why) => Some(refused(why)),
                    _ => Some(api::OTHER),
                };
                if let Some(card) = self.event_at(&home) {
                    (card.busy, card.problem) = (false, problem);
                }
                self.event_refit(&home);
            }
        }
        self.sync_events();
        None
    }
    fn event_at(&mut self, home: &Home) -> Option<&mut Card> {
        let row = match home {
            Home::Window => return self.window_event_mut(),
            Home::Thread(id) => self.panel.thread_row_mut(self.active, id)?,
            Home::Channel(id) => {
                let rows = &mut self.rooms.get_mut(self.active)?.messages;
                rows.iter_mut()
                    .find(|row| row.wire().is_some_and(|m| m.id == *id))?
            }
        };
        row.event_card.as_deref_mut()
    }
    /// Fits the row to its card after the card changed.
    fn event_refit(&mut self, home: &Home) {
        match home {
            Home::Window => {}
            Home::Thread(_) => self.reflow_thread(),
            Home::Channel(id) => self.poll_refit(self.active, false, id),
        }
    }
    /// A click or Enter on `part` of a card. `at` is where its menu opens.
    pub(crate) fn event_press(&mut self, home: Home, part: Part, at: Rect) {
        let Some(card) = self.event_at(&home) else {
            return;
        };
        let (e, now) = (card.event.clone(), card.now);
        match part {
            Part::Link => {
                if let Some(url) = place_link(&e) {
                    self.action = Some(Action::OpenWeb(url))
                }
            }
            Part::More => self.event_menu(&e.id, at),
            Part::Act => {
                let join = match deed(&e, now) {
                    Deed::SignUp | Deed::JoinWaitlist => true,
                    Deed::SignedUp | Deed::OnWaitlist => false,
                    Deed::Join(channel) => return self.join_event(&channel),
                    Deed::None => return,
                };
                if card.busy {
                    return;
                }
                (card.busy, card.problem) = (true, None);
                self.event_refit(&home);
                if let Home::Channel(_) = home {
                    self.leave_spent_button()
                }
                let request = wire::Request::Attend(e.id, e.occurrence_id, join);
                self.event_ask(Ask::Attend(home), request);
            }
        }
    }
    /// Enters the event's voice channel, as the rail does.
    fn join_event(&mut self, channel: &str) {
        if let Some((i, ..)) = self.voice_room(channel) {
            self.tools = Tools::default();
            self.join_voice(i);
        }
    }
}
/// The card's words for a refusal; anything else simply did not work.
fn refused(why: &'static str) -> &'static str {
    match why {
        api::GONE | api::OVER | api::MOVED | api::FORBIDDEN | api::LIMIT | api::LIVE => why,
        _ => api::OTHER,
    }
}
