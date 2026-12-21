//! The channels pane, as the web's: channels in their sections, each carried
//! by its handle within its section or into another one, and sections moved
//! with their channels. Text and voice channels keep their own lists inside
//! each group, as they do in the rail. The keyboard lifts a handle with Space
//! or Enter, moves it with the arrows and drops it the same way. The
//! soundboard pane's sounds are carried the same way, in one list.
use super::frame::{Frame, Paint, item_face};
use super::panes::{Block, Mark, Tone, button, edit};
use super::*;
use stellarr_client::chat_ops::admin::{
    Room,
    order::{Change, Layout, Target},
};

/// A row the pane sorts, or the place a channel leaves its section for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Sort {
    Room(String),
    Section(String),
    /// The channels outside sections.
    Loose,
    Sound(String),
}
/// Where a carried row lands against the row under it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    Before,
    After,
    Into,
}
/// A handle being carried. Pointer drags start once the pointer moves; the
/// keyboard steps through the places the row can go.
pub(super) struct Drag {
    sort: Sort,
    start: (i32, i32),
    active: bool,
    keys: Option<(Vec<(Sort, Place)>, usize)>,
    /// When the column last scrolled under the pointer; 0 until it has.
    tick: u64,
}
/// Where a drop lands and the mark it shows.
pub(super) struct Landing {
    pub mark: Rect,
    pub into: bool,
    change: Moved,
}
/// The order a drop asks for: a channel's or section's move, or the sounds'
/// whole new order.
enum Moved {
    Channels(Change),
    Sounds(Vec<String>),
}

const KINDS: [&str; 2] = ["text", "voice"];

fn rooms<'a>(c: &'a Context, section: Option<&'a str>) -> impl Iterator<Item = &'a Room> + 'a {
    KINDS.into_iter().flat_map(move |kind| {
        c.menu
            .channels
            .iter()
            .filter(move |r| r.kind == kind && r.section_id.as_deref() == section)
    })
}
/// Pixels a carried row scrolls the column this frame with the pointer at
/// `y`: negative is up, 0 away from the edges. The band along each edge is a
/// fifth of the column and at most 72 px; past an edge is full speed.
pub(super) fn edge_speed(y: i32, top: i32, bottom: i32) -> i32 {
    let band = ((bottom - top) as f32 * 0.2).min(72.);
    if band <= 0. {
        return 0;
    }
    let (y, top, bottom) = (y as f32, top as f32, bottom as f32);
    let speed = if y < top + band {
        -14. * ((top + band - y) / band).min(1.)
    } else if y > bottom - band {
        14. * ((y - (bottom - band)) / band).min(1.)
    } else {
        return 0;
    };
    speed.signum() as i32 * (speed.abs().round() as i32).max(1)
}
fn channels_word(n: usize) -> String {
    language::counted(
        n as u64,
        ["kanał", "kanały", "kanałów"],
        ["channel", "channels"],
        ["Kanal", "Kanäle"],
    )
}

impl ChatScene {
    pub(super) fn channels_pane(&self, c: &Context, b: &mut Vec<Block>) {
        let sort = self.can("manageChannels");
        let sorted = |key: Sort, block: Block| {
            if sort {
                Block::Sorted(key, Box::new(block))
            } else {
                block
            }
        };
        b.push(Block::Head(vec![
            button(
                web!("srv.channels.newSection"),
                Act::NewSection,
                Tone::Plain,
            ),
            button(
                web!("srv.channels.newChannel"),
                Act::NewChannel("text"),
                Tone::Primary,
            ),
        ]));
        let row = |r: &Room| {
            let voice = r.kind == "voice";
            sorted(
                Sort::Room(r.id.clone()),
                Block::Item {
                    mark: Mark::Icon(if voice { "speaker" } else { "hash2" }),
                    title: r.name.clone(),
                    detail: if voice {
                        web!("channel.voice")
                    } else {
                        web!("channel.text")
                    }
                    .into(),
                    tag: None,
                    buttons: vec![button(edit(), Act::EditChannel(r.id.clone()), Tone::Plain)],
                },
            )
        };
        b.push(sorted(
            Sort::Loose,
            Block::Section(web!("srv.channels.loose").into()),
        ));
        let loose: Vec<_> = rooms(c, None).map(row).collect();
        if loose.is_empty() {
            b.push(sorted(
                Sort::Loose,
                Block::Note(web!("srv.channels.looseEmpty").into()),
            ));
        }
        b.extend(loose);
        for (n, section) in c.menu.sections.iter().enumerate() {
            if n == 0 {
                b.push(Block::Section(tr!("Sekcje", "Sections", "Bereiche").into()));
            } else {
                b.push(Block::Break);
            }
            let inside: Vec<_> = rooms(c, Some(&section.id)).map(row).collect();
            b.push(sorted(
                Sort::Section(section.id.clone()),
                Block::Item {
                    mark: Mark::Icon("folder"),
                    title: section.name.clone(),
                    detail: channels_word(inside.len()),
                    tag: None,
                    buttons: vec![button(
                        edit(),
                        Act::EditSection(section.id.clone()),
                        Tone::Plain,
                    )],
                },
            ));
            if inside.is_empty() {
                b.push(sorted(
                    Sort::Section(section.id.clone()),
                    Block::Note(web!("srv.channels.sectionEmpty").into()),
                ));
            }
            b.extend(inside);
        }
        if sort {
            b.push(Block::Break);
            b.push(Block::Note(web!("srv.channels.note").into()));
        }
    }

    /// Takes the pointer and keys while a handle is pressed or carried, and
    /// lifts a focused handle from the keyboard. False lets the event through.
    pub(super) fn sort_event(&mut self, e: &Event, f: &Frame) -> bool {
        let space = matches!(e, Event::Text(t) if t == " ");
        let Some(d) = &mut self.sheet.drag else {
            let keyboard = space || matches!(e, Event::Key(Key::Enter | Key::Submit));
            let sort = match (e, &self.sheet.focus) {
                (Event::Down, _) => match self.pointer.and_then(|(x, y)| f.hit(x, y)) {
                    Some(Hit::Grip(sort)) => sort,
                    _ => return false,
                },
                (_, Some(Hit::Grip(sort))) if keyboard => sort.clone(),
                _ => return false,
            };
            self.lift_handle(sort, !keyboard);
            return true;
        };
        if let Some((slots, index)) = &mut d.keys {
            match e {
                Event::Key(Key::Up | Key::Down) => {
                    *index = if matches!(e, Event::Key(Key::Up)) {
                        index.saturating_sub(1)
                    } else {
                        (*index + 1).min(slots.len() - 1)
                    };
                    self.reveal_landing();
                    true
                }
                Event::Key(Key::Enter | Key::Submit) => {
                    self.drop_carried();
                    true
                }
                _ if space => {
                    self.drop_carried();
                    true
                }
                Event::Key(Key::Escape) => {
                    self.sheet.drag = None;
                    true
                }
                Event::Down | Event::Tab { .. } | Event::Blur => {
                    self.sheet.drag = None;
                    false
                }
                _ => false,
            }
        } else {
            match e {
                Event::Move(x, y) => {
                    if !d.active && x.abs_diff(d.start.0).max(y.abs_diff(d.start.1)) >= 5 {
                        d.active = true;
                    }
                    self.pointer = Some((*x, *y));
                    true
                }
                Event::Up => {
                    if d.active {
                        self.drop_carried();
                    } else {
                        self.sheet.drag = None;
                    }
                    self.sheet.pressed = None;
                    true
                }
                Event::Key(Key::Escape) => {
                    self.sheet.drag = None;
                    true
                }
                Event::Scroll(_) => false,
                _ => {
                    self.sheet.drag = None;
                    false
                }
            }
        }
    }
    /// While the pointer carries a handle near the top or bottom of the
    /// column, the column scrolls under it, as the web's list does: faster
    /// towards the edge, up to 14 px a frame. True while it can still move.
    pub(crate) fn sheet_tick(&mut self, now: u64) -> bool {
        if !self
            .sheet
            .drag
            .as_ref()
            .is_some_and(|d| d.active && d.keys.is_none())
        {
            return false;
        }
        let Some((_, y)) = self.pointer else {
            return false;
        };
        let f = self.sheet_frame();
        let bottom = f.save.map_or(f.body.y + f.body.height as i32, |r| r.y);
        let speed = edge_speed(y, f.body.y, bottom);
        let Some(d) = self.sheet.drag.as_mut() else {
            return false;
        };
        // Frames are counted from the last step, so a slow frame scrolls as
        // far as the frames it stands for, and the first one only starts.
        let frames = if d.tick == 0 {
            0
        } else {
            (now.saturating_sub(d.tick) / 16).min(4) as i32
        };
        if speed == 0 {
            d.tick = 0;
            return false;
        }
        if frames > 0 || d.tick == 0 {
            d.tick = now.max(1);
        }
        let next = (self.sheet.scroll + speed * frames).clamp(0, f.max);
        self.sheet.scroll = next;
        speed < 0 && next > 0 || speed > 0 && next < f.max
    }
    fn may_sort(&self, sort: &Sort) -> bool {
        match sort {
            Sort::Sound(_) => {
                self.sheet.board.as_ref().is_some_and(|b| b.can_manage)
                    && self.sheet.sound.is_none()
            }
            _ => self.can("manageChannels"),
        }
    }
    fn lift_handle(&mut self, sort: Sort, pointer: bool) {
        if self.sheet.confirm.is_some() || !self.may_sort(&sort) {
            return;
        }
        if self.sheet.waiting(Wait::Order) {
            self.sheet.error = super::wait_first().into();
            return;
        }
        let keys = if pointer {
            None
        } else {
            let Some(slots) = self.slots(&sort) else {
                return;
            };
            let Some(index) = slots.iter().position(|(s, _)| *s == sort) else {
                return;
            };
            Some((slots, index))
        };
        self.sheet.focus = Some(Hit::Grip(sort.clone()));
        self.sheet.drag = Some(Drag {
            sort,
            start: self.pointer.unwrap_or_default(),
            active: !pointer,
            keys,
            tick: 0,
        });
    }
    /// The places the keyboard steps through, top to bottom. The carried
    /// row stands for where it is now; a group without channels of its kind
    /// takes it at its end.
    fn slots(&self, sort: &Sort) -> Option<Vec<(Sort, Place)>> {
        let c = self.sheet.context.as_ref()?;
        let mut slots = vec![];
        match sort {
            Sort::Section(id) => {
                let at = c.menu.sections.iter().position(|s| s.id == *id)?;
                for (n, s) in c.menu.sections.iter().enumerate() {
                    let place = if n > at { Place::After } else { Place::Before };
                    slots.push((Sort::Section(s.id.clone()), place));
                }
            }
            Sort::Room(id) => {
                let room = c.menu.channels.iter().find(|r| r.id == *id)?;
                let groups = std::iter::once(None)
                    .chain(c.menu.sections.iter().map(|s| Some(s.id.as_str())));
                for group in groups {
                    let rows: Vec<_> = rooms(c, group)
                        .filter(|r| r.kind == room.kind)
                        .map(|r| Sort::Room(r.id.clone()))
                        .collect();
                    let here = group == room.section_id.as_deref();
                    if rows.is_empty() {
                        slots.push((
                            group.map_or(Sort::Loose, |g| Sort::Section(g.into())),
                            Place::Into,
                        ));
                    } else if here {
                        let at = rows.iter().position(|r| *r == *sort)?;
                        for (n, r) in rows.into_iter().enumerate() {
                            let place = if n > at { Place::After } else { Place::Before };
                            slots.push((r, place));
                        }
                    } else {
                        let last = rows.last().cloned()?;
                        slots.extend(rows.into_iter().map(|r| (r, Place::Before)));
                        slots.push((last, Place::After));
                    }
                }
            }
            Sort::Sound(id) => {
                let sounds = &self.sheet.board.as_ref()?.sounds;
                let at = sounds.iter().position(|s| s.id == *id)?;
                for (n, s) in sounds.iter().enumerate() {
                    let place = if n > at { Place::After } else { Place::Before };
                    slots.push((Sort::Sound(s.id.clone()), place));
                }
            }
            Sort::Loose => return None,
        }
        Some(slots)
    }
    /// Where the carried row would land now, with the order change for it.
    pub(super) fn landing(&self, f: &Frame) -> Option<Landing> {
        let d = self.sheet.drag.as_ref().filter(|d| d.active)?;
        let pane = match d.sort {
            Sort::Sound(_) => Pane::Sounds,
            _ => Pane::Channels,
        };
        if self.sheet.pane != pane || !self.may_sort(&d.sort) {
            return None;
        }
        if pane == Pane::Sounds {
            return self.sound_landing(f, d);
        }
        let c = self.sheet.context.as_ref()?;
        let spot = |key: &Sort| f.sorts.iter().find(|(_, s)| s == key).map(|(r, _)| *r);
        let block = |id: &str| self.section_block(f, id);
        let (at, place, rect) = if let Some((slots, index)) = &d.keys {
            let (at, place) = slots.get(*index)?.clone();
            let rect = match (&d.sort, &at) {
                (Sort::Section(_), Sort::Section(id)) => block(id)?,
                _ => spot(&at)?,
            };
            (at, place, rect)
        } else {
            let (x, y) = self.pointer?;
            if !f.body.contains(x, y) {
                return None;
            }
            let (r, at) = f
                .sorts
                .iter()
                .find(|(r, _)| y >= r.y && y < r.y + r.height as i32)?;
            match (&d.sort, at) {
                (Sort::Section(_), Sort::Room(id)) => {
                    let section = c
                        .menu
                        .channels
                        .iter()
                        .find(|x| x.id == *id)?
                        .section_id
                        .clone()?;
                    let rect = block(&section)?;
                    let after = y >= rect.y + rect.height as i32 / 2;
                    (Sort::Section(section), Place::side(after), rect)
                }
                (Sort::Section(_), Sort::Section(id)) => {
                    let rect = block(id)?;
                    let after = y >= rect.y + rect.height as i32 / 2;
                    (at.clone(), Place::side(after), rect)
                }
                (Sort::Room(_), Sort::Room(_)) => {
                    let after = y >= r.y + r.height as i32 / 2;
                    (at.clone(), Place::side(after), *r)
                }
                (Sort::Room(_), Sort::Section(_) | Sort::Loose) => (at.clone(), Place::Into, *r),
                _ => return None,
            }
        };
        let layout = Layout {
            rooms: c.menu.channels.clone(),
            sections: c.menu.sections.clone(),
        };
        let (index, target) = target(&layout, &d.sort, &at, place)?;
        // Sections stand apart, so their line sits in the gap between them.
        let gap = if matches!(d.sort, Sort::Section(_)) {
            15
        } else {
            1
        };
        let mark = match place {
            Place::Into => rect,
            Place::Before => Rect::new(rect.x, rect.y - gap, rect.width, 2),
            Place::After => Rect::new(rect.x, rect.y + rect.height as i32 + gap - 2, rect.width, 2),
        };
        Some(Landing {
            mark,
            into: place == Place::Into,
            change: Moved::Channels(Change {
                seen: Arc::new(layout),
                index,
                target,
            }),
        })
    }
    /// Where a carried sound lands: before or after the row under it, as
    /// the sounds' whole new order.
    fn sound_landing(&self, f: &Frame, d: &Drag) -> Option<Landing> {
        let sounds = &self.sheet.board.as_ref()?.sounds;
        let (at, place, rect) = if let Some((slots, index)) = &d.keys {
            let (at, place) = slots.get(*index)?.clone();
            let rect = f.sorts.iter().find(|(_, s)| *s == at).map(|(r, _)| *r)?;
            (at, place, rect)
        } else {
            let (x, y) = self.pointer?;
            if !f.body.contains(x, y) {
                return None;
            }
            let (r, at) = f
                .sorts
                .iter()
                .find(|(r, _)| y >= r.y && y < r.y + r.height as i32)?;
            (at.clone(), Place::side(y >= r.y + r.height as i32 / 2), *r)
        };
        let (Sort::Sound(carried), Sort::Sound(other)) = (&d.sort, &at) else {
            return None;
        };
        let mut ids: Vec<String> = sounds.iter().map(|s| s.id.clone()).collect();
        let before = ids.clone();
        let from = ids.iter().position(|id| id == carried)?;
        let id = ids.remove(from);
        let to = ids
            .iter()
            .position(|id| id == other)
            .map_or(from, |o| if place == Place::After { o + 1 } else { o });
        ids.insert(to.min(ids.len()), id);
        if ids == before {
            return None;
        }
        let mark = match place {
            Place::After => Rect::new(rect.x, rect.y + rect.height as i32 - 1, rect.width, 2),
            _ => Rect::new(rect.x, rect.y - 1, rect.width, 2),
        };
        Some(Landing {
            mark,
            into: false,
            change: Moved::Sounds(ids),
        })
    }
    /// A section's own row with its channels.
    fn section_block(&self, f: &Frame, id: &str) -> Option<Rect> {
        let c = self.sheet.context.as_ref()?;
        let mut rect: Option<Rect> = None;
        for (r, s) in &f.sorts {
            let inside = match s {
                Sort::Section(other) => other == id,
                Sort::Room(room) => c
                    .menu
                    .channels
                    .iter()
                    .any(|x| x.id == *room && x.section_id.as_deref() == Some(id)),
                Sort::Loose | Sort::Sound(_) => false,
            };
            if inside {
                rect = Some(rect.map_or(*r, |a| {
                    let bottom = (a.y + a.height as i32).max(r.y + r.height as i32);
                    let top = a.y.min(r.y);
                    Rect::new(a.x, top, a.width, (bottom - top) as u32)
                }));
            }
        }
        rect
    }
    fn drop_carried(&mut self) {
        let landing = self.landing(&self.sheet_frame());
        self.sheet.drag = None;
        match landing.map(|l| l.change) {
            Some(Moved::Channels(change)) => {
                self.sheet_send(Wait::Order, Op::Admin(Request::Order(Some(change))))
            }
            Some(Moved::Sounds(ids)) => {
                // Shown at once; a refusal reads the server's order again.
                if let Some(board) = &mut self.sheet.board {
                    let board = Arc::make_mut(board);
                    board
                        .sounds
                        .sort_by_key(|s| ids.iter().position(|id| *id == s.id));
                }
                self.sheet_send(
                    Wait::Order,
                    Op::Board(Box::new(stellarr_client::voice::board::Request::Order(ids))),
                )
            }
            None => {}
        }
    }
    /// Scrolls the pane so the keyboard's place stays in sight.
    fn reveal_landing(&mut self) {
        let f = self.sheet_frame();
        let Some(l) = self.landing(&f) else { return };
        let (top, bottom) = (f.body.y + 8, f.body.y + f.body.height as i32 - 16);
        if l.mark.y < top {
            self.sheet.scroll = (self.sheet.scroll - (top - l.mark.y)).max(0);
        } else if l.mark.y + l.mark.height as i32 > bottom {
            self.sheet.scroll =
                (self.sheet.scroll + (l.mark.y + l.mark.height as i32 - bottom)).min(f.max);
        }
    }
    /// The carried row's look: the row itself held in place, its name under
    /// the pointer and the mark where it lands.
    pub(super) fn place_drag(&self, f: &mut Frame) {
        let Some(d) = self.sheet.drag.as_ref().filter(|d| d.active) else {
            return;
        };
        let held = match &d.sort {
            Sort::Section(id) => self.section_block(f, id),
            sort => f.sorts.iter().find(|(_, s)| s == sort).map(|(r, _)| *r),
        };
        if let Some(r) = held {
            f.paint.push(Paint::Lifted(r));
        }
        if let Some(l) = self.landing(f) {
            f.paint.push(Paint::Landing(l.mark, l.into));
        }
        if d.keys.is_none()
            && let Some((x, y)) = self.pointer
            && let Some(name) = self.carried_name(&d.sort)
        {
            let face = item_face(Some(&d.sort));
            let w = face.width(&name) + 52;
            f.paint
                .push(Paint::Carried(Rect::new(x + 12, y - 18, w, 36), name, face));
        }
    }
    fn carried_name(&self, sort: &Sort) -> Option<String> {
        let c = self.sheet.context.as_ref()?;
        match sort {
            Sort::Room(id) => c
                .menu
                .channels
                .iter()
                .find(|r| r.id == *id)
                .map(|r| format!("{}{}", if r.kind == "voice" { "" } else { "#" }, r.name)),
            Sort::Section(id) => c
                .menu
                .sections
                .iter()
                .find(|s| s.id == *id)
                .map(|s| s.name.clone()),
            Sort::Sound(id) => self
                .sheet
                .board
                .as_ref()?
                .sounds
                .iter()
                .find(|s| s.id == *id)
                .map(|s| format!("{}  {}", s.glyph, s.name)),
            Sort::Loose => None,
        }
    }
    /// The server's order after a move: the sheet takes it as its own.
    pub(super) fn order_read(&mut self, layout: Arc<Layout>) {
        if let Some(c) = &mut self.sheet.context {
            c.menu.channels = layout.rooms.clone();
            c.menu.sections = layout.sections.clone();
        }
    }
}
impl Place {
    fn side(after: bool) -> Self {
        if after { Self::After } else { Self::Before }
    }
}

/// The order change for a drop, or none when the row would stay put.
fn target(layout: &Layout, carried: &Sort, at: &Sort, place: Place) -> Option<(usize, Target)> {
    let after = place == Place::After;
    match (carried, at, place) {
        (Sort::Section(id), Sort::Section(other), Place::Before | Place::After) => {
            let i = layout.sections.iter().position(|s| s.id == *id)?;
            let o = layout.sections.iter().position(|s| s.id == *other)?;
            if i == o || (after && o + 1 == i) || (!after && i + 1 == o) {
                return None;
            }
            Some((i, Target::SectionBeside { other: o, after }))
        }
        (Sort::Room(id), Sort::Room(other), Place::Before | Place::After) => {
            let i = layout.rooms.iter().position(|r| r.id == *id)?;
            let o = layout.rooms.iter().position(|r| r.id == *other)?;
            let (room, dest) = (&layout.rooms[i], &layout.rooms[o]);
            if i == o || room.kind != dest.kind {
                return None;
            }
            // Next to its own neighbour on the side it already sits.
            let between = layout.rooms[i.min(o) + 1..i.max(o)]
                .iter()
                .any(|r| r.kind == room.kind && r.section_id == room.section_id);
            if room.section_id == dest.section_id && after == (o < i) && !between {
                return None;
            }
            Some((i, Target::Beside { other: o, after }))
        }
        (Sort::Room(id), Sort::Section(_) | Sort::Loose, Place::Into) => {
            let i = layout.rooms.iter().position(|r| r.id == *id)?;
            let section = match at {
                Sort::Section(s) => Some(s.clone()),
                _ => None,
            };
            if layout.rooms[i].section_id == section {
                return None;
            }
            Some((i, Target::Section(section)))
        }
        _ => None,
    }
}
