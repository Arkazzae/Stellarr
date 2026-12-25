//! The rail's drags, as the web's `lib/drag`: a channel or a section sorted
//! among all lists of its kind, folded ones included, and a person carried
//! onto a voice channel. The pointer carries up and down only.
use super::slots::{self, Carried, List, Slot};
use super::*;
use stellarr_client::chat_ops::admin::{
    Request,
    order::{Change, Target},
    voice_members as people,
};
use stellarr_ui::text::{Face, LineBox};

pub(super) struct Drag {
    /// Where the pointer pressed.
    start: (i32, i32),
    /// The box of what was picked up, as it stood then.
    from: Rect,
    active: bool,
    source: Source,
    handle: Control,
    tick: u64,
    /// Carried by keys: over which slot, or over which voice channel.
    keys: Option<usize>,
}
enum Source {
    Section,
    Room,
    /// Someone seated in the voice channel of that index.
    Person(usize, people::Participant),
}
/// A group of the rail as it stands at rest, in pixels of its content.
struct Stand {
    group: usize,
    /// Its caption, and where its rows start.
    top: i32,
    body: i32,
    rows: Vec<(Control, i32, i32)>,
}
impl Stand {
    /// Where its last row of either kind ends, or its last text channel.
    fn end(&self, text: bool) -> i32 {
        let mut rows = self.rows.iter().rev();
        rows.find(|(c, ..)| !text || matches!(c, Channel(_)))
            .map_or(self.body, |(_, top, height)| top + height)
    }
}
/// What one list of a sort holds: indices into the server's layout.
#[derive(Default)]
struct Held {
    section: Option<String>,
    /// The group to light up, if it is folded.
    group: Option<usize>,
    items: Vec<usize>,
}
/// A channel or a section being carried, measured with the rail at rest.
struct Sort {
    lists: Vec<Held>,
    carried: Carried,
    /// Its own height, without the gap a section keeps below it.
    tall: u32,
    slots: Vec<Slot>,
    home: usize,
}
/// Where what is carried is now.
pub(super) struct Lift {
    sort: Sort,
    slot: Slot,
    pub handle: Control,
    /// Its top, in pixels of the rail's content.
    pub top: i32,
    pub keys: bool,
    /// The folded group that would take it.
    pub into: Option<usize>,
}
impl Lift {
    /// Whether what starts `y` px down the content goes along.
    pub fn holds(&self, y: i32) -> bool {
        let own = &self.sort.carried;
        (own.top..own.top + own.height).contains(&y)
    }
    /// How far what starts `y` px down the content moves.
    pub fn moves(&self, y: i32) -> i32 {
        if self.holds(y) {
            self.top - self.sort.carried.top
        } else {
            slots::shift(y, self.sort.carried, self.slot)
        }
    }
    /// Where it was picked up: its top, and its height without the gap.
    pub fn rest(&self) -> (i32, u32) {
        (self.sort.carried.top, self.sort.tall)
    }
    /// What is carried, as an index into the server's layout.
    fn item(&self) -> usize {
        let Sort { lists, carried, .. } = &self.sort;
        lists[carried.list].items[carried.index]
    }
    /// What dropping it there asks the server for; nothing at home.
    fn change(&self, nav: &Navigation) -> Option<Change> {
        let Sort { lists, carried, .. } = &self.sort;
        let slot = self.slot;
        if (slot.list, slot.index) == (carried.list, carried.index) {
            return None;
        }
        let index = self.item();
        let list = &lists[slot.list];
        let others: Vec<_> = list.items.iter().copied().filter(|i| *i != index).collect();
        let beside = match others.get(slot.index) {
            Some(&other) => Some((other, false)),
            None => others.last().map(|&other| (other, true)),
        };
        let target = match beside {
            Some((other, after)) if matches!(self.handle, Group(_)) => {
                Target::SectionBeside { other, after }
            }
            Some((other, after)) => Target::Beside { other, after },
            None => Target::Section(list.section.clone()),
        };
        Some(Change {
            index,
            target,
            seen: nav.layout.clone(),
        })
    }
    /// Its name, its place counted from one, and a channel's group.
    fn words(&self, nav: &Navigation) -> Option<(String, usize, usize, Option<String>)> {
        let Sort { lists, carried, .. } = &self.sort;
        let list = &lists[self.slot.list];
        let count = list.items.len() + usize::from(self.slot.list != carried.list);
        let position = self.slot.index + 1;
        if matches!(self.handle, Group(_)) {
            let name = nav.layout.sections.get(self.item())?.name.clone();
            return Some((name, position, count, None));
        }
        let room = nav.layout.rooms.get(self.item())?;
        let mut sections = nav.layout.sections.iter();
        let group = match &list.section {
            Some(id) => sections.find(|s| s.id == *id)?.name.clone(),
            None if room.kind == "voice" => web!("shell.voiceChannels").into(),
            None => web!("shell.textChannels").into(),
        };
        Some((room.name.clone(), position, count, Some(group)))
    }
}

impl Navigation {
    pub(super) fn room(&self, c: Control) -> Option<usize> {
        self.groups
            .iter()
            .flat_map(|g| &g.rows)
            .find(|(row, _)| *row == c)
            .map(|(_, i)| *i)
    }
    fn section(&self, i: usize) -> Option<usize> {
        let SectionKey::Section(id) = &self.groups.get(i)?.key else {
            return None;
        };
        self.layout.sections.iter().position(|s| s.id == *id)
    }
    /// The row of a channel or the caption of a section, by its id.
    fn row_of(&self, id: &str) -> Option<Control> {
        let section = |g: &Section| matches!(&g.key, SectionKey::Section(s) if s == id);
        if let Some(i) = self.groups.iter().position(section) {
            return Some(Group(i));
        }
        let mut rows = self.groups.iter().flat_map(|g| &g.rows);
        rows.find(|(_, j)| self.layout.rooms[*j].id == id)
            .map(|&(c, _)| c)
    }
}

impl ChatScene {
    pub(super) fn rail_rect(&self, handle: Control) -> Option<Rect> {
        let mut rect = None;
        self.nav(|c, r| {
            if c == handle {
                rect = Some(r)
            }
        });
        rect
    }
    /// Where the rail's content starts on the screen.
    pub(super) fn rail_origin(&self) -> i32 {
        self.geometry.rail.y - self.shell.rail_y
    }
    fn stands(&self) -> Vec<Stand> {
        let origin = self.rail_origin();
        let mut out: Vec<Stand> = vec![];
        self.nav(|c, r| {
            let top = r.y - origin;
            match (c, out.last_mut()) {
                (Group(group), _) => out.push(Stand {
                    group,
                    top,
                    body: top + r.height as i32,
                    rows: vec![],
                }),
                (Channel(_) | Voice(_), Some(stand)) => stand.rows.push((c, top, r.height as i32)),
                // A channel's open threads are part of its item.
                (ThreadRow(..), Some(stand)) => {
                    if let Some((_, y, height)) = stand.rows.last_mut() {
                        *height = top + r.height as i32 - *y
                    }
                }
                _ => {}
            }
        });
        out
    }

    fn lift(&self, nav: &Navigation, keyboard: bool, now: u64) -> Option<Drag> {
        let handle = if keyboard {
            self.focus.focused?
        } else {
            self.hit()?
        };
        let from = self.rail_rect(handle)?;
        let start = if keyboard {
            (from.x, from.y)
        } else {
            self.pointer?
        };
        let sort = self.suggestions.allowed("manageChannels");
        let source = match handle {
            Occupant(i, n) => {
                let v = self.voice.as_ref()?;
                let person = v.members.get(&v.rooms.get(i)?.id)?.get(n)?;
                if !self.occupant_movable(&person.user_id) {
                    return None;
                }
                Source::Person(
                    i,
                    people::Participant {
                        user_id: person.user_id.clone(),
                        display_name: person.display_name.clone(),
                    },
                )
            }
            Group(i) if sort => nav.section(i).map(|_| Source::Section)?,
            Voice(_) | Channel(_) if sort => nav.room(handle).map(|_| Source::Room)?,
            _ => return None,
        };
        let keys = match &source {
            _ if !keyboard => None,
            Source::Person(i, _) => Some(*i),
            _ => Some(self.measure(nav, handle)?.home),
        };
        Some(Drag {
            start,
            from,
            source,
            handle,
            tick: now,
            active: keyboard,
            keys,
        })
    }

    /// Every list what `handle` names can go to, and its slots.
    fn measure(&self, nav: &Navigation, handle: Control) -> Option<Sort> {
        let stands = self.stands();
        let mut lists = vec![];
        let mut held = vec![];
        let mut gap = 0;
        let item = if let Group(i) = handle {
            let bottom =
                |s: &Stand| s.end(false) + if self.empty_section(s.group) { 29 } else { 0 };
            let named = stands.iter().filter(|s| nav.section(s.group).is_some());
            let named: Vec<_> = named.collect();
            // A section takes the space under it along.
            gap = if named.len() > 1 { 16 } else { 0 };
            lists.push(List {
                items: named
                    .iter()
                    .map(|s| (s.top, bottom(s) - s.top + gap))
                    .collect(),
                end: bottom(named.last()?) + gap,
                closed: false,
            });
            held.push(Held {
                items: named.iter().filter_map(|s| nav.section(s.group)).collect(),
                ..Default::default()
            });
            nav.section(i)?
        } else {
            let text = matches!(handle, Channel(_));
            let kind = |c: &Control| matches!(c, Channel(_)) == text;
            let loose = if text {
                SectionKey::Text
            } else {
                SectionKey::Voice
            };
            let of = |key: &SectionKey| stands.iter().find(|s| nav.groups[s.group].key == *key);
            if of(&loose).is_none() {
                // Loose channels keep their place while there are none.
                let above = of(&SectionKey::Text).map(|s| s.end(false));
                lists.push(List {
                    end: above
                        .unwrap_or_else(|| 12 + self.events_row(Rect::default(), &mut |_, _| {})),
                    ..Default::default()
                });
                held.push(Held::default());
            }
            for s in &stands {
                let g = &nav.groups[s.group];
                let section = match &g.key {
                    SectionKey::Section(id) => Some(id.clone()),
                    key if *key == loose => None,
                    _ => continue,
                };
                let items: Vec<_> = g.rows.iter().filter(|(c, _)| kind(c)).collect();
                let closed = self.shell.collapsed.contains(&s.group);
                let rows = s.rows.iter().filter(|(c, ..)| kind(c));
                lists.push(List {
                    items: if closed {
                        vec![(s.body, 0); items.len()]
                    } else {
                        rows.map(|&(_, top, height)| (top, height)).collect()
                    },
                    end: s.end(text),
                    closed,
                });
                held.push(Held {
                    section,
                    group: closed.then_some(s.group),
                    items: items.into_iter().map(|r| r.1).collect(),
                });
            }
            nav.room(handle)?
        };
        let (list, index) = held.iter().enumerate().find_map(|(n, h)| {
            let at = h.items.iter().position(|i| *i == item)?;
            Some((n, at))
        })?;
        if lists[list].closed {
            return None;
        }
        let &(top, height) = lists[list].items.get(index)?;
        let carried = Carried {
            list,
            index,
            top,
            height,
        };
        let slots = slots::slots(&lists, carried);
        let home = |s: &Slot| (s.list, s.index) == (list, index);
        Some(Sort {
            home: slots.iter().position(home)?,
            lists: held,
            carried,
            tall: (height - gap).max(0) as u32,
            slots,
        })
    }
    /// The part of the content that a channel or a section takes, by its id.
    pub(super) fn rail_span(&self, id: &str) -> Option<(i32, i32)> {
        let nav = self.shell.navigation.as_ref()?;
        let own = self.measure(nav, nav.row_of(id)?)?.carried;
        Some((own.top, own.height))
    }
    /// Where a channel or a section is over, and where it is drawn.
    fn lifted(&self, nav: &Navigation, d: &Drag) -> Option<Lift> {
        let sort = self.measure(nav, d.handle)?;
        // Where it was grabbed stays under the pointer.
        let held = self.pointer.map_or(sort.carried.top, |(_, y)| {
            y - d.start.1 + d.from.y - self.rail_origin()
        });
        let at = match d.keys {
            Some(k) => k.min(sort.slots.len() - 1),
            None => slots::nearest(&sort.slots, held),
        };
        let slot = sort.slots[at];
        // Over a folded group, which opens no room, it docks right under
        // the caption that lights up.
        let top = if d.keys.is_some() || slot.room == 0 {
            slot.lands
        } else {
            let lands = || sort.slots.iter().map(|s| s.lands);
            held.clamp(lands().min()?, lands().max()?)
        };
        Some(Lift {
            top,
            into: sort.lists[slot.list].group,
            slot,
            sort,
            handle: d.handle,
            keys: d.keys.is_some(),
        })
    }
    /// The channel or section being carried, if one is.
    pub(super) fn rail_lift(&self) -> Option<Lift> {
        let nav = self.shell.navigation.as_ref()?;
        let d = nav.drag.as_ref().filter(|d| d.active)?;
        match d.source {
            Source::Person(..) => None,
            _ => self.lifted(nav, d),
        }
    }

    /// The open voice channels that take the person being carried, in the
    /// rail's order, each with its top and height. Staff carry people
    /// anywhere; you go only where a click would take you.
    fn zones(&self, nav: &Navigation, from: usize, user: &str) -> Vec<(usize, i32, i32)> {
        let takes = |i: usize| {
            if i == from || user != self.shell.me_id {
                return true;
            }
            let Some(room) = nav.room(Voice(i)).map(|j| &nav.layout.rooms[j]) else {
                return false;
            };
            let v = self.voice.as_ref();
            let inside = v.and_then(|v| v.members.get(&room.id)).map_or(0, Vec::len);
            room.user_limit == 0 || inside < room.user_limit
        };
        let rows = self.stands().into_iter().flat_map(|s| s.rows);
        rows.filter_map(|(c, top, height)| match c {
            Voice(i) if takes(i) => Some((i, top, height)),
            _ => None,
        })
        .collect()
    }
    /// The voice channel the person being carried is over, found by the
    /// pointer's height alone, as what it carries can't move sideways.
    fn zone(&self, nav: &Navigation, d: &Drag) -> Option<usize> {
        let Source::Person(from, m) = &d.source else {
            return None;
        };
        let zones = self.zones(nav, *from, &m.user_id);
        let over = match d.keys {
            Some(i) => zones.iter().find(|z| z.0 == i),
            None => {
                let y = self.pointer?.1 - self.rail_origin();
                zones.iter().find(|z| (z.1..z.1 + z.2).contains(&y))
            }
        };
        over.map(|z| z.0)
    }
    /// Who is being carried, and the voice channel under them.
    pub(super) fn rail_carry(&self) -> Option<(&str, Option<usize>)> {
        let nav = self.shell.navigation.as_ref()?;
        let d = nav.drag.as_ref().filter(|d| d.active)?;
        let Source::Person(_, m) = &d.source else {
            return None;
        };
        Some((&m.user_id, self.zone(nav, d)))
    }
    /// What is carried is still there and may still be moved.
    fn drag_holds(&self, d: &Drag) -> bool {
        match &d.source {
            Source::Person(i, m) => {
                let v = self.voice.as_ref();
                let seats = v.and_then(|v| v.members.get(&v.rooms.get(*i)?.id));
                self.occupant_movable(&m.user_id)
                    && seats.is_some_and(|s| s.iter().any(|p| p.user_id == m.user_id))
            }
            _ => self.suggestions.allowed("manageChannels"),
        }
    }

    pub fn rail_key_focus(&self) -> bool {
        self.shell.navigation.as_ref().is_some_and(|nav| {
            nav.drag.is_some()
                || matches!(
                    self.focus.focused,
                    Some(Channel(_) | Group(_) | Voice(_) | Occupant(..))
                )
        }) && self.rail_shown()
            && !self.tools.is_open()
            && !self.appearance.open
            && !self.social.open
    }

    /// How the focused row is carried with the keyboard, if it can be.
    pub(crate) fn drag_hint(&self) -> Option<&'static str> {
        if !self.rail_key_focus() || self.dragging_rail() {
            return None;
        }
        let nav = self.shell.navigation.as_ref()?;
        Some(match self.lift(nav, true, 0)?.source {
            Source::Section => tr!(
                "Naciśnij spację, aby podnieść sekcję. Strzałkami przesuń ją, spacją upuść, Escape anuluje.",
                "Press Space to pick up the section. Use the arrows to move it, Space to drop it, Escape to cancel.",
                "Drücken Sie die Leertaste, um den Bereich anzuheben. Verschieben Sie ihn mit den Pfeiltasten, legen Sie ihn mit der Leertaste ab, Escape bricht ab."
            ),
            Source::Room => web!("shell.reorderInstructions"),
            Source::Person(..) => web!("shell.dragInstructions"),
        })
    }

    /// What a screen reader hears of what is being carried, and where.
    pub fn rail_drag_status(&self) -> Option<String> {
        let nav = self.shell.navigation.as_ref()?;
        let d = nav.drag.as_ref().filter(|d| d.active)?;
        if let Source::Person(from, m) = &d.source {
            let over = self.zone(nav, d);
            return Some(match over.filter(|i| d.keys.is_none() || i != from) {
                Some(i) => {
                    let name = &nav.layout.rooms[nav.room(Voice(i))?].name;
                    tr_fmt!(
                        "Nad kanałem {name}.",
                        "Over channel {name}.",
                        "Über Kanal {name}."
                    )
                }
                None if m.user_id == self.shell.me_id => web!("shell.dragSelfLifted").into(),
                None => {
                    let name = &m.display_name;
                    tr_fmt!(
                        "Podniesiono użytkownika {name}.",
                        "Picked up user {name}.",
                        "{name} ausgewählt."
                    )
                }
            });
        }
        let lift = self.lifted(nav, d)?;
        let (name, position, count, group) = lift.words(nav)?;
        Some(match (group, lift.change(nav).is_none()) {
            (None, true) => tr_fmt!(
                "Podniesiono sekcję {name}, pozycja {position} z {count}.",
                "Picked up section {name}, position {position} of {count}.",
                "Bereich {name} ausgewählt, Position {position} von {count}."
            ),
            (None, false) => tr_fmt!(
                "Sekcja {name}, pozycja {position} z {count}.",
                "Section {name}, position {position} of {count}.",
                "Bereich {name}, Position {position} von {count}."
            ),
            (Some(group), true) => tr_fmt!(
                "Podniesiono kanał {name}, pozycja {position} z {count} w grupie {group}.",
                "Picked up channel {name}, position {position} of {count} in {group}.",
                "Kanal {name} ausgewählt, Position {position} von {count} in {group}."
            ),
            (Some(group), false) => tr_fmt!(
                "Kanał {name}, pozycja {position} z {count} w grupie {group}.",
                "Channel {name}, position {position} of {count} in {group}.",
                "Kanal {name}, Position {position} von {count} in {group}."
            ),
        })
    }

    pub(crate) fn cancel_rail_drag(&mut self) {
        if let Some(nav) = &mut self.shell.navigation {
            nav.drag = None;
        }
        self.focus.pressed = None;
    }

    pub(crate) fn reveal_rail(&mut self, c: Control) {
        if let Some(r) = self.rail_rect(c) {
            self.reveal_box(r.y, r.height.min(self.rail_sizes().row) as i32);
        }
    }
    /// The same for a reader, with what stands beside it.
    pub(crate) fn read_rail(&mut self, c: Control) {
        if let Some(r) = self.rail_rect(c) {
            let height = r.height.min(self.rail_sizes().row) as i32;
            let rail = self.geometry.rail;
            self.pull_rail(into_view_beside(rail.y, rail.height as i32, r.y, height));
        }
    }
    /// Scrolls just far enough for a box of the screen to be in the rail.
    fn reveal_box(&mut self, top: i32, height: i32) {
        let rail = self.geometry.rail;
        self.pull_rail(into_view(rail.y, rail.height as i32, top, height));
    }
    fn pull_rail(&mut self, delta: i32) {
        let rail = self.geometry.rail;
        let max = (self.nav(|_, _| {}) - rail.height as i32).max(0);
        self.shell.rail_y = (self.shell.rail_y + delta).clamp(0, max);
    }

    pub(crate) fn rail_tick(&mut self, now: u64) -> bool {
        self.list_tick(now);
        self.launcher_tick(now) | self.drag_tick(now) | self.rail_motion_tick(now)
    }
    /// Scrolls the rail under what the pointer holds near its edges.
    fn drag_tick(&mut self, now: u64) -> bool {
        let nav = self.shell.navigation.as_ref();
        let Some(d) = nav.and_then(|n| n.drag.as_ref()).filter(|d| d.active) else {
            return false;
        };
        if !self.drag_holds(d) {
            self.end_drag(false, now);
            return true;
        }
        let (Some((_, y)), None) = (self.pointer, d.keys) else {
            return false;
        };
        let r = self.geometry.rail;
        let speed = slots::edge_speed(y - r.y, r.height as i32);
        let frames = (now.saturating_sub(d.tick) / 16).min(4);
        let old = self.shell.rail_y;
        let max = (self.nav(|_, _| {}) - r.height as i32).max(0);
        let next = (old + speed * frames as i32).clamp(0, max);
        if frames > 0
            && let Some(d) = self.shell.navigation.as_mut().and_then(|n| n.drag.as_mut())
        {
            d.tick = now;
        }
        self.shell.rail_y = next;
        old != next || speed < 0 && next > 0 || speed > 0 && next < max
    }

    pub(crate) fn rail_drag(&mut self, e: &Event, now: u64) -> bool {
        if self.channel_menu_event(e)
            || self.launcher_event(e)
            || self.bar_event(e)
            || self.code_bar_drag(e)
        {
            return true;
        }
        let Some(nav) = &self.shell.navigation else {
            return false;
        };
        let space = matches!(e, Event::Text(s) if s == " ");
        let Some(d) = nav.drag.as_ref() else {
            let keyboard = space
                || matches!(e, Event::Key(Key::Enter))
                    && matches!(self.focus.focused, Some(Occupant(..)));
            let finger = matches!(e, Event::Lift);
            if !matches!(e, Event::Down) && !finger && !(keyboard && self.rail_key_focus()) {
                return false;
            }
            let Some(mut d) = self.lift(nav, keyboard, now) else {
                return false;
            };
            if keyboard || finger {
                d.active = true;
                self.shell.settle = None;
                self.focus.hovered = None;
            }
            let active = d.active;
            self.shell.navigation.as_mut().unwrap().drag = Some(d);
            return active;
        };
        let keyboard = d.keys.is_some();
        match e {
            Event::Move(..) | Event::Leave if keyboard => false,
            Event::Move(x, y) => {
                if !d.active {
                    // `ACTIVATION_DISTANCE`: up to 6 px it is still a click.
                    let (dx, dy) = (x - d.start.0, y - d.start.1);
                    if dx * dx + dy * dy <= 36 {
                        return false;
                    }
                    let nav = self.shell.navigation.as_mut().unwrap();
                    let d = nav.drag.as_mut().unwrap();
                    d.tick = now;
                    d.active = true;
                    self.shell.settle = None;
                    self.focus.pressed = None;
                    self.focus.hovered = None;
                }
                self.pointer = Some((*x, *y));
                true
            }
            Event::Key(key @ (Key::Up | Key::Down)) if keyboard => {
                self.step_drag(matches!(key, Key::Down));
                true
            }
            Event::Scroll(delta) if d.active => {
                let max = (self.nav(|_, _| {}) - self.geometry.rail.height as i32).max(0);
                self.shell.rail_y = i64::from(self.shell.rail_y)
                    .saturating_add(*delta)
                    .clamp(0, i64::from(max)) as i32;
                true
            }
            _ => {
                let drop = if keyboard {
                    space || matches!(e, Event::Key(Key::Enter))
                } else {
                    matches!(e, Event::Up)
                };
                let cancel = matches!(
                    e,
                    Event::Key(Key::Escape) | Event::Leave | Event::Blur | Event::Down
                );
                if !drop && !cancel {
                    return d.active;
                }
                if !d.active {
                    self.shell.navigation.as_mut().unwrap().drag = None;
                    return false;
                }
                self.end_drag(drop, now);
                !matches!(e, Event::Blur | Event::Leave)
            }
        }
    }
    /// One step of what the keyboard carries, which stays in view.
    fn step_drag(&mut self, down: bool) {
        let Some(nav) = &self.shell.navigation else {
            return;
        };
        let Some(d) = &nav.drag else { return };
        let step = |at: usize, count: usize| {
            if down {
                (at + 1).min(count - 1)
            } else {
                at.saturating_sub(1)
            }
        };
        let (key, top, height) = if let Source::Person(from, m) = &d.source {
            let zones = self.zones(nav, *from, &m.user_id);
            let Some(at) = zones.iter().position(|z| Some(z.0) == d.keys) else {
                return;
            };
            zones[step(at, zones.len())]
        } else {
            let Some(sort) = self.measure(nav, d.handle) else {
                return;
            };
            let at = step(d.keys.unwrap_or(sort.home), sort.slots.len());
            (at, sort.slots[at].lands, sort.tall as i32)
        };
        let nav = self.shell.navigation.as_mut().unwrap();
        nav.drag.as_mut().unwrap().keys = Some(key);
        let tall = height.min(self.geometry.rail.height as i32);
        self.reveal_box(top + self.rail_origin(), tall);
    }
    /// Lets go: what was dropped moves at once and eases into its place, or
    /// back to where it was.
    fn end_drag(&mut self, dropped: bool, now: u64) {
        let nav = self.shell.navigation.as_mut();
        let Some(d) = nav.and_then(|nav| nav.drag.take()) else {
            return;
        };
        let dropped = dropped && self.drag_holds(&d);
        self.focus.pressed = None;
        if d.keys.is_some() {
            self.focus.focused = Some(d.handle);
        }
        let nav = self.shell.navigation.as_ref().unwrap();
        if let Source::Person(from, m) = &d.source {
            let to = self.zone(nav, &d).filter(|i| dropped && i != from);
            self.carried_onto(*from, to, m);
        } else if let Some(mut lift) = self.lifted(nav, &d) {
            if !dropped {
                (lift.slot, lift.into) = (lift.sort.slots[lift.sort.home], None);
            }
            self.set_down(&lift, dropped, now);
        }
        if d.keys.is_some()
            && let Some(c) = self.focus.focused
        {
            self.reveal_rail(c);
        }
        self.refresh();
    }
    /// A channel or a section let go, over its own place if it was not
    /// dropped.
    fn set_down(&mut self, lift: &Lift, dropped: bool, now: u64) {
        let Some(nav) = &self.shell.navigation else {
            return;
        };
        let section = matches!(lift.handle, Group(_));
        let id = if section {
            nav.layout.sections[lift.item()].id.clone()
        } else {
            nav.layout.rooms[lift.item()].id.clone()
        };
        let change = lift.change(nav);
        self.shell.drag_result = Some(match lift.words(nav).filter(|_| dropped) {
            Some((name, position, count, None)) => tr_fmt!(
                "Upuszczono sekcję {name} na pozycji {position} z {count}.",
                "Dropped section {name} at position {position} of {count}.",
                "Bereich {name} auf Position {position} von {count} abgelegt."
            ),
            Some((name, position, count, Some(group))) => tr_fmt!(
                "Upuszczono kanał {name} na pozycji {position} z {count} w grupie {group}.",
                "Dropped channel {name} at position {position} of {count} in {group}.",
                "Kanal {name} auf Position {position} von {count} in {group} abgelegt."
            ),
            None if section => web!("shell.sectionCancelled").into(),
            None => web!("shell.reorderCancelled").into(),
        });
        if let Some(change) = change {
            self.submit_rail_move(Request::Order(Some(change)));
        }
        // Into a folded group it goes unseen.
        if lift.into.is_none()
            && let Some((top, _)) = self.rail_span(&id)
        {
            self.shell.settle = Some(paint::Settle {
                id,
                from: lift.top - top,
                at: now,
            });
        }
    }
    /// A person let go over the channel `to`: you join it as a click would,
    /// anyone else is moved by the server.
    fn carried_onto(&mut self, from: usize, to: Option<usize>, member: &people::Participant) {
        let (Some(nav), Some(v)) = (&self.shell.navigation, &self.voice) else {
            return;
        };
        // The row and the call must still name the same channel.
        let channel = |i: usize| {
            let room = v.rooms.get(i)?;
            let listed = &nav.layout.rooms[nav.room(Voice(i))?];
            (listed.id == room.id).then(|| people::Channel {
                id: room.id.clone(),
                name: room.name.clone(),
            })
        };
        let there = to.and_then(|i| Some((i, channel(from)?, channel(i)?)));
        let Some((i, from, to)) = there else {
            self.shell.drag_result = Some(web!("shell.dragCancelled").into());
            return;
        };
        let name = &to.name;
        if member.user_id == self.shell.me_id {
            self.shell.drag_result = Some(tr_fmt!(
                "Przenosimy Cię na kanał {name}.",
                "Moving you to channel {name}.",
                "Sie werden in den Kanal {name} verschoben."
            ));
            self.activate(Voice(i));
            return;
        }
        let user = &member.display_name;
        self.shell.drag_result = Some(tr_fmt!(
            "Upuszczono użytkownika {user} na kanale {name}.",
            "Dropped user {user} on channel {name}.",
            "{user} auf Kanal {name} abgelegt."
        ));
        let change = people::Change {
            member: member.clone(),
            from,
            to: Some(to),
        };
        self.submit_rail_move(Request::VoiceMembers(Some(Box::new(change))));
    }

    /// The rows where they are drawn while a channel or a section is
    /// carried, for whoever reads the window instead of looking at it.
    pub(crate) fn shifted_rail(&self, list: &[(Control, Rect)]) -> Option<Vec<(Control, Rect)>> {
        let lift = self.rail_lift()?;
        let origin = self.rail_origin();
        let mut rows = list.to_vec();
        for (c, r) in &mut rows {
            if matches!(
                c,
                Group(_)
                    | Channel(_)
                    | Voice(_)
                    | ThreadList(_)
                    | ThreadRow(..)
                    | Occupant(..)
                    | ChannelCog(_)
                    | VoiceCog(_)
                    | VoiceMark(_)
                    | RailSettings(Some(_))
            ) {
                r.y += lift.moves(r.y - origin);
            }
        }
        Some(rows)
    }

    pub(crate) fn dragging_rail(&self) -> bool {
        let nav = self.shell.navigation.as_ref();
        nav.and_then(|n| n.drag.as_ref()).is_some_and(|d| d.active)
    }
    /// What the keyboard carries, which keeps its outline.
    pub(crate) fn carried_by_keys(&self) -> Option<Control> {
        let d = self.shell.navigation.as_ref()?.drag.as_ref()?;
        d.keys.map(|_| d.handle)
    }

    /// `.voice-occupant-overlay`: the copy of a person that follows the
    /// pointer up and down, over everything. Their own row stays.
    pub(crate) fn paint_rail_drag(&self, s: &mut Surface) {
        let Some(nav) = &self.shell.navigation else {
            return;
        };
        let Some(d) = nav.drag.as_ref().filter(|d| d.active) else {
            return;
        };
        let Source::Person(from, m) = &d.source else {
            return;
        };
        let y = match d.keys {
            Some(i) if i == *from => d.from.y,
            Some(i) => {
                let zones = self.zones(nav, *from, &m.user_id);
                let at = zones.iter().find(|z| z.0 == i);
                at.map_or(d.from.y, |z| z.1 + self.rail_origin())
            }
            None => d.from.y + self.pointer.map_or(0, |p| p.1 - d.start.1),
        };
        let card = Rect::new(d.from.x, y, 190, 34);
        let tones = &self.appearance.tones;
        s.shadow(card, 6, 8, 24, tones.elev_drawer);
        s.rounded(card, 6, tones.surface_pop);
        s.border(card, 6, 1, LINE);
        view::avatar(self, s, card.x + 9, card.y + 5, 24, &m.user_id, None);
        view::label_face(
            s,
            card.x + 41,
            LineBox::centred(13, card.y, card.height),
            card.x + 181,
            &m.display_name,
            Face::regular(13),
            INK,
        );
    }
}
