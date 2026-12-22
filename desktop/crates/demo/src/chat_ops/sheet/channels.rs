//! The channels pane, as the web's: the channels without a section and then
//! every section with its own, in one list. A channel is carried by its
//! handle to any place among the channels of its kind, a section to any
//! among the sections with all it holds, and the rest makes room. Text and
//! voice channels keep their own lists in each group, as they do in the rail.
use super::frame::{Frame, Paint};
use super::panes::{Block, Button, Tone, button};
use super::piece::{Drawn, Piece, Said};
use super::sorting::Sort;
use super::*;
use crate::appearance::rows::{SMALL, TITLE, Words, px, snap};
use crate::controls::{Place, State};
use crate::shell::slots::{self, Carried, List, Slot};
use std::rc::Rc;
use stellarr_client::chat_ops::admin::order::{Change, Layout, Target};
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::{BASE, Calm, FAST, Keyframes, STANDARD, Timing};

/// `.ss-cap`, a section's name, and what a group without channels says.
const CAPTION: Words = Words::new(12, 600, 160, DIM);
const SECTION: Words = Words::new(15, 550, 160, INK);
const EMPTY: Words = Words::new(13, 400, 160, DIM);
/// `.sec-row`: over and under what is in it, and between its parts.
const PAD: i32 = 14;
const GAP: i32 = 16;
/// How far the channels of a section stand in.
const INDENT: i32 = 24;
/// `.ss-kind:empty`.
const NONE: i32 = 4;
/// `[data-drag="shifted"]`, with the web's own rule for less motion.
const ASIDE: Timing = BASE.calm(Calm::None);
/// `[data-settling]`: how much of the way back is still ahead.
const SETTLE: Keyframes<f32> =
    Keyframes::new(BASE.ms, STANDARD, 0., &[(0., 1.), (1., 0.)]).calm(Calm::None);

/// How wide and tall a handle is, how far it reaches out of its place on
/// both sides, and what it takes of its row with the space after it.
fn grip(touch: bool) -> (u32, u32, i32) {
    if touch { (44, 44, 10) } else { (24, 32, 6) }
}
/// Where the words of a row `w` wide begin, after its handle and an icon if
/// it has a `mark`, and how much room they have before its button.
fn words_at(w: u32, touch: bool, indent: i32, mark: bool) -> (i32, u32) {
    let (wide, _, out) = grip(touch);
    let mark = if mark { 16 + GAP } else { 0 };
    let from = indent + wide as i32 - 2 * out + GAP + mark;
    (from, room_for(w, from))
}
/// The room for words from `from` on, before the button.
fn room_for(w: u32, from: i32) -> u32 {
    let edit = edit(Act::NewSection, String::new());
    let button = Place::Sheet.width(&edit.control()) as i32;
    (w as i32 - from - GAP - button).max(40) as u32
}
fn edit(act: Act, said: String) -> Button {
    button(web!("common.edit"), act, Tone::Plain).said(said)
}
pub(super) fn rooms(n: usize) -> String {
    language::counted(
        n as u64,
        ["kanał", "kanały", "kanałów"],
        ["channel", "channels"],
        ["Kanal", "Kanäle"],
    )
}
/// What the lists hold and in which order, to tell when it changed.
pub(super) fn order(layout: &Layout) -> Vec<String> {
    let sections = layout.sections.iter().map(|s| s.id.clone());
    let rooms = layout.rooms.iter().map(|r| {
        let section = r.section_id.as_deref().unwrap_or_default();
        format!("{} {} {section}", r.kind, r.id)
    });
    sections.chain(rooms).collect()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum What {
    Caption,
    Section(usize),
    Room(usize),
    /// No channels here.
    Empty,
}
/// A line of the list at rest. Lengths are in 64ths of a pixel.
struct Line {
    what: What,
    /// 0 for what has no section, then the sections in their order.
    group: usize,
    /// Its top, from the list's.
    y: i32,
    tall: i32,
    /// A rule is the first pixel of it.
    ruled: bool,
}
impl Line {
    /// Its top and height in whole pixels.
    fn spot(&self) -> (i32, i32) {
        spot(self.y, self.y + self.tall)
    }
}
fn spot(from: i32, to: i32) -> (i32, i32) {
    (snap(from), snap(to) - snap(from))
}
/// The channels of a kind in a group.
struct Shelf {
    group: usize,
    voice: bool,
    /// Which channel, its top and its height in whole pixels.
    rooms: Vec<(usize, i32, i32)>,
    end: i32,
}
/// The list as it stands with nothing carried.
struct Stand {
    lines: Vec<Line>,
    shelves: Vec<Shelf>,
    /// The top and height of each section with its channels.
    sections: Vec<(i32, i32)>,
    end: i32,
}
impl Stand {
    /// From `rest` 64ths of a pixel under its place, as [`Frame::rest`].
    fn new(order: &Layout, w: u32, touch: bool, rest: i32) -> Self {
        let mut lines = vec![];
        let mut shelves = vec![];
        let mut sections = vec![];
        let mut y = rest;
        let mut add = |y: &mut i32, what: What, group: usize, ruled: bool, tall: i32| {
            let line = Line {
                what,
                group,
                y: *y,
                tall: tall + px(i32::from(ruled)),
                ruled,
            };
            *y += line.tall;
            let spot = line.spot();
            lines.push(line);
            spot
        };
        let row = |words: Words, name: &str, small: &str, room: u32| {
            let copy = words.tall(name, room) + px(2) + SMALL.tall(small, room);
            px(2 * PAD) + copy.max(px(grip(touch).1 as i32))
        };
        for group in 0..=order.sections.len() {
            let from = y;
            let section = group.checked_sub(1).map(|i| &order.sections[i]);
            let id = section.map(|s| s.id.as_str());
            let held = || {
                let rooms = order.rooms.iter().enumerate();
                rooms.filter(move |(_, r)| r.section_id.as_deref() == id)
            };
            if let Some(section) = section {
                let (_, room) = words_at(w, touch, 0, false);
                let tall = row(SECTION, &section.name, &rooms(held().count()), room);
                add(&mut y, What::Section(group - 1), group, true, tall);
            } else {
                add(&mut y, What::Caption, 0, false, px(PAD) + CAPTION.line());
            }
            for voice in [false, true] {
                let mut rooms = vec![];
                for (i, room) in held().filter(|(_, r)| (r.kind == "voice") == voice) {
                    let (_, wide) = words_at(w, touch, indent(group), true);
                    let tall = row(TITLE, &room.name, kind(voice), wide);
                    // The one right under the caption has no rule over it.
                    let ruled = group > 0 || voice || !rooms.is_empty();
                    let (top, height) = add(&mut y, What::Room(i), group, ruled, tall);
                    rooms.push((i, top, height));
                }
                if rooms.is_empty() {
                    y += px(NONE);
                }
                let end = snap(y);
                shelves.push(Shelf {
                    group,
                    voice,
                    rooms,
                    end,
                });
            }
            if held().next().is_none() {
                let tall = px(22) + EMPTY.tall(empty(group), w);
                add(&mut y, What::Empty, group, false, tall);
            }
            if group > 0 {
                sections.push(spot(from, y));
            }
        }
        Self {
            lines,
            shelves,
            sections,
            end: y,
        }
    }
    /// Where a channel or a section stands with all it holds.
    fn place_of(&self, order: &Layout, sort: &Sort) -> Option<(i32, i32)> {
        match sort {
            Sort::Section(id) => {
                let i = order.sections.iter().position(|s| s.id == *id)?;
                self.sections.get(i).copied()
            }
            Sort::Room(id) => {
                let i = order.rooms.iter().position(|r| r.id == *id)?;
                let mut rooms = self.shelves.iter().flat_map(|s| &s.rooms);
                rooms.find(|r| r.0 == i).map(|r| (r.1, r.2))
            }
            Sort::Sound(_) => None,
        }
    }
}
fn kind(voice: bool) -> &'static str {
    if voice {
        web!("channel.voice")
    } else {
        web!("channel.text")
    }
}
fn indent(group: usize) -> i32 {
    if group > 0 { INDENT } else { 0 }
}
fn empty(group: usize) -> &'static str {
    if group == 0 {
        web!("srv.channels.looseEmpty")
    } else {
        web!("srv.channels.sectionEmpty")
    }
}

/// Where something is held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum At {
    /// Its top, on the screen.
    Pointer(i32),
    /// Over which of the places it can go to.
    Slot(usize),
    /// Where it was picked up.
    Home,
}
/// A channel or a section on its way.
pub(super) struct Lift {
    section: bool,
    /// What each list it can go to is of, and holds.
    lists: Vec<(usize, Vec<usize>)>,
    carried: Carried,
    slots: Vec<Slot>,
    home: usize,
    /// The slot it is over, and its top from the list's.
    pub over: usize,
    pub top: i32,
    keys: bool,
}
impl Lift {
    /// `list` is where the list begins on the screen.
    fn new(order: &Layout, stand: &Stand, sort: &Sort, at: At, list: i32) -> Option<Self> {
        let mut lists = vec![];
        let mut held = vec![];
        let item = match sort {
            Sort::Section(id) => {
                let (top, tall) = stand.sections.last()?;
                lists.push(List {
                    items: stand.sections.clone(),
                    end: top + tall,
                    closed: false,
                });
                held.push((0, (0..stand.sections.len()).collect()));
                order.sections.iter().position(|s| s.id == *id)?
            }
            Sort::Room(id) => {
                let i = order.rooms.iter().position(|r| r.id == *id)?;
                let voice = order.rooms[i].kind == "voice";
                for shelf in stand.shelves.iter().filter(|s| s.voice == voice) {
                    lists.push(List {
                        items: shelf.rooms.iter().map(|r| (r.1, r.2)).collect(),
                        end: shelf.end,
                        closed: false,
                    });
                    held.push((shelf.group, shelf.rooms.iter().map(|r| r.0).collect()));
                }
                i
            }
            Sort::Sound(_) => return None,
        };
        let found = |(n, (_, items)): (usize, &(usize, Vec<usize>))| {
            let at = items.iter().position(|i| *i == item)?;
            Some((n, at))
        };
        let (list_at, index) = held.iter().enumerate().find_map(found)?;
        let (top, height) = lists[list_at].items[index];
        let carried = Carried {
            list: list_at,
            index,
            top,
            height,
        };
        let slots = slots::slots(&lists, carried);
        let home = |s: &Slot| (s.list, s.index) == (list_at, index);
        let home = slots.iter().position(home)?;
        let (over, top) = match at {
            At::Home => (home, top),
            At::Slot(i) => {
                let i = i.min(slots.len() - 1);
                (i, slots[i].lands)
            }
            At::Pointer(y) => {
                let lands = || slots.iter().map(|s| s.lands);
                let top = y - list;
                let held = top.clamp(lands().min()?, lands().max()?);
                (slots::nearest(&slots, top), held)
            }
        };
        Some(Self {
            section: matches!(sort, Sort::Section(_)),
            lists: held,
            carried,
            slots,
            home,
            over,
            top,
            keys: matches!(at, At::Slot(_)),
        })
    }
    /// The place above or below this one.
    pub fn next(&self, down: bool) -> usize {
        if down {
            (self.over + 1).min(self.slots.len() - 1)
        } else {
            self.over.saturating_sub(1)
        }
    }
    pub fn tall(&self) -> i32 {
        self.carried.height
    }
    fn holds(&self, y: i32) -> bool {
        (self.carried.top..self.carried.top + self.carried.height).contains(&y)
    }
    /// How far what stands at `y` goes from there.
    fn moves(&self, y: i32) -> i32 {
        if self.holds(y) {
            self.top - self.carried.top
        } else {
            slots::shift(y, self.carried, self.slots[self.over])
        }
    }
    fn item(&self) -> usize {
        self.lists[self.carried.list].1[self.carried.index]
    }
    /// What dropping it there asks the server for; nothing at home.
    fn change(&self, order: &Arc<Layout>) -> Option<Change> {
        if self.over == self.home {
            return None;
        }
        let slot = self.slots[self.over];
        let index = self.item();
        let (group, items) = &self.lists[slot.list];
        let others: Vec<_> = items.iter().copied().filter(|i| *i != index).collect();
        let beside = match others.get(slot.index) {
            Some(&other) => Some((other, false)),
            None => others.last().map(|&other| (other, true)),
        };
        let target = match beside {
            Some((other, after)) if self.section => Target::SectionBeside { other, after },
            Some((other, after)) => Target::Beside { other, after },
            None => {
                let section = group.checked_sub(1).map(|i| order.sections[i].id.clone());
                Target::Section(section)
            }
        };
        Some(Change {
            index,
            target,
            seen: order.clone(),
        })
    }
    /// What a reader hears of it: its name, its place counted from one, and
    /// the group a channel is in.
    fn said(&self, order: &Layout, [channel, section]: [&str; 2]) -> String {
        let slot = self.slots[self.over];
        let (group, items) = &self.lists[slot.list];
        let count = items.len() + usize::from(slot.list != self.carried.list);
        let (form, name) = if self.section {
            (section, &order.sections[self.item()].name)
        } else {
            (channel, &order.rooms[self.item()].name)
        };
        let group = group
            .checked_sub(1)
            .map_or(web!("srv.channels.loose"), |i| &order.sections[i].name);
        let (position, count) = ((slot.index + 1).to_string(), count.to_string());
        language::filled(
            form,
            &[
                ("name", name),
                ("position", &position),
                ("count", &count),
                ("group", group),
            ],
        )
    }
}
/// One let go of, on the way to its place.
pub(crate) struct Settling {
    sort: Sort,
    /// How far below its place it was let go, and when.
    from: i32,
    at: u64,
}

impl ChatScene {
    pub(super) fn channels_pane(&self, c: &Context, b: &mut Vec<Block>) {
        let count = c.menu.channels.len();
        b.push(Block::Counted(
            web!("srv.channels.title").into(),
            count.to_string(),
        ));
        self.sheet.refused(b);
        let drag = self.sheet.drag.as_ref();
        b.push(Block::Own(Box::new(Tree {
            order: shown(c),
            hold: drag.and_then(|d| Some((d.sort().clone(), d.at(self.pointer)?))),
            settling: self
                .sheet
                .settling
                .as_ref()
                .map(|s| (s.sort.clone(), s.from, s.at)),
        })));
        let add = |label, act| button(label, act, Tone::Plain).icon("plus", 15);
        b.push(Block::Foot(
            web!("srv.channels.note").into(),
            vec![
                add(web!("srv.channels.newSection"), Act::NewSection),
                add(web!("srv.channels.newChannel"), Act::NewChannel("text")),
            ],
        ));
    }
    /// A channel or a section carried `at` a place of the list.
    pub(super) fn channel_at(&self, f: &Frame, sort: &Sort, at: At) -> Option<Lift> {
        let order = shown(self.sheet.context.as_ref()?);
        let list = f.tree?;
        let stand = Stand::new(&order, list.width, f.touch, f.tree_rest);
        Lift::new(&order, &stand, sort, at, list.y)
    }
    /// What the pointer or the keyboard carries through the list.
    pub(super) fn channel_lift(&self, f: &Frame) -> Option<Lift> {
        let d = self.sheet.drag.as_ref()?;
        self.channel_at(f, d.sort(), d.at(self.pointer)?)
    }
    /// Tells a reader what became of what is carried.
    pub(super) fn tell_carried(&mut self, lift: &Lift, forms: [&str; 2]) {
        let Some(c) = &self.sheet.context else { return };
        self.sheet.told = lift.said(&shown(c), forms);
    }
    /// Says that a channel or a section is over another place.
    pub(super) fn carried_on(&mut self, f: &Frame) {
        let Some(lift) = self.channel_lift(f) else {
            return;
        };
        let Some(d) = &mut self.sheet.drag else {
            return;
        };
        if d.passed(lift.over) {
            let moved = [
                web_form!("shell.reorderMoved"),
                web_form!("shell.sectionMoved"),
            ];
            self.tell_carried(&lift, moved);
        }
    }
    /// Lets go of a channel or a section: dropped, it is at once where it
    /// lands, and the server is asked to put it there.
    pub(super) fn set_channel_down(&mut self, f: &Frame, dropped: bool, now: u64) {
        let lift = self.channel_lift(f);
        let Some(d) = self.sheet.drag.take() else {
            return;
        };
        let (Some(lift), Some(c), Some(list)) = (lift, &mut self.sheet.context, f.tree) else {
            return;
        };
        let order = Arc::new(shown(c));
        let change = lift.change(&order).filter(|_| dropped);
        let next = change
            .as_ref()
            .and_then(|change| order.moved(change.index, &change.target).ok());
        if let Some(next) = &next {
            c.menu.channels.clone_from(&next.rooms);
            c.menu.sections.clone_from(&next.sections);
        }
        let next = next.as_ref().unwrap_or(&order);
        let stand = Stand::new(next, list.width, f.touch, f.tree_rest);
        if let Some((top, _)) = stand.place_of(next, d.sort())
            && top != lift.top
        {
            self.sheet.settling = Some(Settling {
                sort: d.sort().clone(),
                from: lift.top - top,
                at: now,
            });
        }
        self.sheet.told = if dropped {
            let forms = [
                web_form!("shell.reorderDropped"),
                web_form!("shell.sectionDropped"),
            ];
            lift.said(&order, forms)
        } else {
            cancelled(d.sort()).into()
        };
        if let Some(change) = change {
            self.sheet.error.clear();
            self.sheet_send(Wait::Order, Op::Admin(Request::Order(Some(change))));
        }
    }
    /// The server's order after a move, unless another is on its way.
    pub(super) fn order_read(&mut self, layout: Arc<Layout>) {
        if self.sheet.waiting(Wait::Order) {
            return;
        }
        if let Some(c) = &mut self.sheet.context {
            c.menu.channels.clone_from(&layout.rooms);
            c.menu.sections.clone_from(&layout.sections);
        }
        self.recheck_channels();
    }
    /// Lets go of what is carried when the lists change under it.
    pub(super) fn recheck_channels(&mut self) {
        let s = &mut self.sheet;
        let Some(d) = (s.drag.as_ref()).filter(|d| !matches!(d.sort(), Sort::Sound(_))) else {
            return;
        };
        let now = s.context.as_ref().map(|c| order(&shown(c)));
        if now.is_none_or(|now| !d.saw(&now)) {
            s.told = cancelled(d.sort()).into();
            s.drag = None;
        }
    }
}
fn cancelled(sort: &Sort) -> &'static str {
    if matches!(sort, Sort::Section(_)) {
        web!("shell.sectionCancelled")
    } else {
        web!("shell.reorderCancelled")
    }
}
/// The order the pane shows.
pub(super) fn shown(c: &Context) -> Layout {
    Layout {
        rooms: c.menu.channels.clone(),
        sections: c.menu.sections.clone(),
    }
}

struct Tree {
    order: Layout,
    hold: Option<(Sort, At)>,
    settling: Option<(Sort, i32, u64)>,
}
impl Piece for Tree {
    fn place(self: Box<Self>, f: &mut Frame, at: Rect) -> u32 {
        let order = &self.order;
        let rest = f.rest;
        let stand = Stand::new(order, at.width, f.touch, rest);
        f.tree_rest = rest;
        f.tree = Some(Rect::new(at.x, at.y, at.width, snap(stand.end) as u32));
        let lift = self.hold.as_ref();
        let lift = lift.and_then(|(sort, to)| Lift::new(order, &stand, sort, *to, at.y));
        let back = self.settling.as_ref().filter(|_| lift.is_none());
        let back = back.and_then(|(sort, from, since)| {
            Some((stand.place_of(order, sort)?, Away::Back(*from, *since)))
        });
        let on = |(y, tall): (i32, i32)| Rect::new(at.x, at.y + y, at.width, tall as u32);
        // What is carried lies over the rest.
        let mut over: Vec<Paint> = vec![];
        for line in &stand.lines {
            let (y, tall) = line.spot();
            let key = match line.what {
                What::Caption => "caption".to_owned(),
                What::Section(i) => format!("section {}", order.sections[i].id),
                What::Room(i) => format!("room {}", order.rooms[i].id),
                What::Empty => match line.group.checked_sub(1) {
                    Some(i) => format!("empty {}", order.sections[i].id),
                    None => "empty".to_owned(),
                },
            };
            let held = lift.as_ref().is_some_and(|l| l.holds(y));
            let away = match (&lift, back) {
                (Some(l), _) if held && !l.keys => Away::Held(l.moves(y)),
                (Some(l), _) => Away::Aside(l.moves(y)),
                (_, Some(((top, high), away))) if (top..top + high).contains(&y) => away,
                _ => Away::Home,
            };
            let of = Rc::new(Of { key, away });
            let row = on((y, tall));
            if held && over.is_empty() {
                let whole = lift.as_ref().map_or((y, tall), |l| {
                    let Carried { top, height, .. } = l.carried;
                    (top, height)
                });
                let ground = Box::new(Ground(of.clone()));
                over.push(Paint::Own(on(whole), ground));
            }
            let mut parts = vec![];
            let body = |inside, x| Body {
                of: of.clone(),
                inside,
                x,
                tall: line.tall,
                ruled: line.ruled,
                spare: px(y) - line.y,
            };
            let body = match line.what {
                What::Caption => body(Inside::Line(CAPTION, web!("srv.channels.loose"), PAD), 0),
                What::Empty => body(Inside::Line(EMPTY, empty(line.group), 10), 0),
                What::Section(i) => {
                    let section = &order.sections[i];
                    let whole = on(stand.sections[i]);
                    f.sorts.push((whole, Sort::Section(section.id.clone())));
                    let rooms = order.rooms.iter();
                    let id = Some(section.id.as_str());
                    let count = rooms.filter(|r| r.section_id.as_deref() == id).count();
                    let name = [("name", section.name.as_str())];
                    parts.push((
                        Sort::Section(section.id.clone()),
                        language::filled(web_form!("srv.channels.moveSection"), &name),
                        edit(
                            Act::EditSection(section.id.clone()),
                            language::filled(web_form!("settings.editSection"), &name),
                        ),
                    ));
                    let small = self::rooms(count);
                    let (x, _) = words_at(at.width, f.touch, 0, false);
                    body(Inside::Row(SECTION, None, section.name.clone(), small), x)
                }
                What::Room(i) => {
                    let room = &order.rooms[i];
                    let voice = room.kind == "voice";
                    f.sorts.push((row, Sort::Room(room.id.clone())));
                    let name = [("name", room.name.as_str())];
                    parts.push((
                        Sort::Room(room.id.clone()),
                        language::filled(web_form!("srv.channels.moveChannel"), &name),
                        edit(
                            Act::EditChannel(room.id.clone()),
                            language::filled(web_form!("settings.editChannel"), &name),
                        ),
                    ));
                    let mark = if voice { "speaker" } else { "hash2" };
                    let small = kind(voice).to_owned();
                    let (x, _) = words_at(at.width, f.touch, indent(line.group), true);
                    let words = Inside::Row(TITLE, Some(mark), room.name.clone(), small);
                    body(words, x)
                }
            };
            let x = row.x
                + indent(if matches!(line.what, What::Room(_)) {
                    line.group
                } else {
                    0
                });
            let middle = body.middle(px(row.y));
            let mut paint = vec![Paint::Own(row, Box::new(body))];
            for (sort, name, mut deed) in parts {
                let (w, h, out) = grip(f.touch);
                let r = Rect::new(x - out, snap(middle - px(h as i32) / 2), w, h);
                let handle = Grip {
                    of: of.clone(),
                    name,
                    section: matches!(sort, Sort::Section(_)),
                    held,
                };
                f.targets.push((r, Hit::Grip(sort), true));
                paint.push(Paint::Own(r, Box::new(handle)));
                let (wide, high) = f.button(&deed);
                let end = at.x + at.width as i32 - wide as i32;
                let r = deed.at(end, middle - px(high as i32) / 2, (wide, high));
                f.targets.push((r, Hit::Act(deed.act.clone()), true));
                let deed = Edit {
                    of: of.clone(),
                    deed,
                };
                paint.push(Paint::Own(r, Box::new(deed)));
            }
            if held {
                over.append(&mut paint)
            } else {
                f.paint.append(&mut paint)
            }
        }
        f.paint.append(&mut over);
        f.spare = stand.end - px(snap(stand.end)) - rest;
        snap(stand.end) as u32
    }
    fn ruled(&self) -> bool {
        false
    }
    /// Its foot has no rule over it.
    fn begins(&self) -> bool {
        true
    }
    #[cfg(test)]
    fn words(&self) -> String {
        let stand = Stand::new(&self.order, 700, false, 0);
        let line = |line: &Line| match line.what {
            What::Caption => web!("srv.channels.loose").to_owned(),
            What::Section(i) => format!("[{}]", self.order.sections[i].name),
            What::Room(i) => {
                let room = &self.order.rooms[i];
                format!("{} | {}", room.name, kind(room.kind == "voice"))
            }
            What::Empty => empty(line.group).to_owned(),
        };
        let lines: Vec<_> = stand.lines.iter().map(line).collect();
        lines.join("\n")
    }
}

/// Where a line is, away from its place.
#[derive(Clone, Copy)]
enum Away {
    Home,
    /// Carried by the pointer: there at once.
    Held(i32),
    /// Making room, or carried by the keyboard: it slides there.
    Aside(i32),
    /// Let go of so far under its place, then: it slides back.
    Back(i32, u64),
}
/// What every part of a line knows of it.
struct Of {
    key: String,
    away: Away,
}
impl Of {
    /// `r` where the line is now.
    fn moved(&self, s: &mut Surface, r: Rect) -> Rect {
        let by = match self.away {
            Away::Home => 0,
            Away::Held(by) => by,
            Away::Aside(by) => s
                .ease_in("sheet.channel", &self.key, 0., by as f32, ASIDE)
                .round() as i32,
            Away::Back(from, at) => (from as f32 * s.play_from(at, &SETTLE)).round() as i32,
        };
        Rect::new(r.x, r.y + by, r.width, r.height)
    }
    fn strays(&self) -> i32 {
        match self.away {
            Away::Home => 0,
            Away::Held(by) | Away::Aside(by) | Away::Back(by, _) => by.abs(),
        }
    }
    /// Nothing is pointed at while something is carried.
    fn rests(&self) -> bool {
        matches!(self.away, Away::Home | Away::Back(..))
    }
}
/// `[data-drag="carried"]`: what is carried has a ground of its own, 8 px
/// past it on every side.
struct Ground(Rc<Of>);
impl Drawn for Ground {
    fn draw(&self, c: &ChatScene, s: &mut Surface, r: Rect, _: State) {
        let r = self.0.moved(s, r);
        s.shadow(r, 6, 4, 14, c.appearance.tones.elev_pop);
        let wide = Rect::new(r.x - 8, r.y - 8, r.width + 16, r.height + 16);
        s.rounded(wide, 14, CARD);
    }
    fn strays(&self) -> i32 {
        self.0.strays() + 24
    }
}
enum Inside {
    /// Words alone, so far under the line's top.
    Line(Words, &'static str, i32),
    /// A name over what it is, after a handle and an icon.
    Row(Words, Option<&'static str>, String, String),
}
struct Body {
    of: Rc<Of>,
    inside: Inside,
    /// Where its words begin.
    x: i32,
    /// Its height in 64ths of a pixel, and how far its top is over the whole
    /// one it is painted from.
    tall: i32,
    spare: i32,
    ruled: bool,
}
impl Body {
    /// The middle of what is under its rule, painted from `y`.
    fn middle(&self, y: i32) -> i32 {
        let rule = px(i32::from(self.ruled));
        y - self.spare + rule + (self.tall - rule) / 2
    }
}
impl Drawn for Body {
    fn draw(&self, c: &ChatScene, s: &mut Surface, r: Rect, _: State) {
        let r = self.of.moved(s, r);
        let y = px(r.y) - self.spare;
        if self.ruled {
            s.border_start(
                Rect::new(r.x, r.y, r.width, 1),
                c.appearance.tones.line_subtle,
            );
        }
        let (words, mark, name, small) = match &self.inside {
            Inside::Line(words, text, down) => {
                for (y, line) in words.lines(text, y + px(*down), r.width) {
                    words.face().draw(s, r.x, y, line, DIM);
                }
                return;
            }
            Inside::Row(words, mark, name, small) => (*words, mark, name, small),
        };
        let x = r.x + self.x;
        let room = room_for(r.width, self.x);
        let middle = self.middle(px(r.y));
        if let Some(mark) = mark {
            icon(s, mark, x - 16 - GAP, snap(middle - px(8)), 16, DIM);
        }
        let tall = words.tall(name, room) + px(2) + SMALL.tall(small, room);
        let top = middle - tall / 2;
        for (y, line) in words.lines(name, top, room) {
            words.face().draw(s, x, y, line, INK);
        }
        let top = top + words.tall(name, room) + px(2);
        for (y, line) in SMALL.lines(small, top, room) {
            SMALL.face().draw(s, x, y, line, DIM);
        }
    }
    fn strays(&self) -> i32 {
        self.of.strays()
    }
    fn said(&self) -> Said {
        let (name, detail) = match &self.inside {
            Inside::Line(_, text, _) => ("", *text),
            Inside::Row(_, _, name, small) => (name.as_str(), small.as_str()),
        };
        Said {
            name: name.into(),
            detail: detail.into(),
            ..Said::default()
        }
    }
}
/// `.ss-grip`: what a line is carried by.
struct Grip {
    of: Rc<Of>,
    name: String,
    section: bool,
    held: bool,
}
impl Drawn for Grip {
    fn draw(&self, c: &ChatScene, s: &mut Surface, r: Rect, at: State) {
        let r = self.of.moved(s, r);
        let wash = c.appearance.tones.surface_hover;
        let hot = at.hot && self.of.rests();
        let rest = Color::rgba(wash.r, wash.g, wash.b, 0);
        let (wash, ink) = if hot { (wash, INK) } else { (rest, DIM) };
        let wash = s.ease("sheet.grip", &self.of.key, wash, FAST);
        let ink = s.ease("sheet.grip.ink", &self.of.key, ink, FAST);
        s.rounded(r, 6, wash);
        let (x, y) = ((r.width as i32 - 16) / 2, (r.height as i32 - 16) / 2);
        icon(s, "grip", r.x + x, r.y + y, 16, ink);
        if at.focus {
            let around = Rect::new(r.x - 2, r.y - 2, r.width + 4, r.height + 4);
            s.border(around, 8, 2, BRAND);
        }
    }
    fn strays(&self) -> i32 {
        self.of.strays()
    }
    fn said(&self) -> Said {
        let how = if self.section {
            web!("shell.sectionInstructions")
        } else {
            web!("shell.reorderInstructions")
        };
        Said {
            name: self.name.clone(),
            detail: how.into(),
            chosen: self.held.then_some(true),
            ..Said::default()
        }
    }
}
/// The button at a line's end.
struct Edit {
    of: Rc<Of>,
    deed: Button,
}
impl Drawn for Edit {
    fn draw(&self, c: &ChatScene, s: &mut Surface, r: Rect, at: State) {
        let r = self.of.moved(s, r);
        let still = self.of.rests();
        let at = State {
            hot: at.hot && still,
            down: at.down && still,
            ..at
        };
        let kit = c.kit(Place::Sheet, CARD);
        kit.button(s, r, &self.deed.control(), at);
    }
    fn strays(&self) -> i32 {
        self.of.strays()
    }
    fn said(&self) -> Said {
        Said {
            name: self.deed.said.clone(),
            ..Said::default()
        }
    }
}

#[cfg(test)]
mod tests;
