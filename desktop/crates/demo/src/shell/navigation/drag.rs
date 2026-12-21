use super::*;
use stellarr_client::chat_ops::admin::{
    Request,
    order::{Change, Target},
    voice_members as people,
};
use stellarr_ui::text::centred;

pub(crate) struct Preview {
    pub rows: Vec<(Control, Rect)>,
    pub rect: Rect,
    pub handle: Control,
    pub keyboard: bool,
}

pub(super) struct Drag {
    start: (i32, i32),
    active: bool,
    source: Source,
    handle: Control,
    offset: i32,
    tick: u64,
    keys: Option<Keys>,
}
struct Keys {
    slots: Vec<(Control, bool)>,
    index: usize,
}

enum Source {
    Section(usize),
    Room(usize),
    Person(usize, people::Participant),
}
enum DropAction {
    Join(usize),
    Submit(Request),
}
struct Destination {
    mark: Rect,
    action: DropAction,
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
}

impl ChatScene {
    fn rail_at(&self) -> Option<(Control, Rect)> {
        let (x, y) = self.pointer?;
        if self.overlay()
            || (self.geometry.viewport.x == 0 && !self.shell.drawer)
            || !self.geometry.rail.contains(x, y)
        {
            return None;
        }
        let mut row = None;
        self.nav(|c, r| {
            if r.contains(x, y) && !matches!(c, Level(_) | Occupant(..)) {
                row = Some((c, r))
            }
        });
        row
    }

    fn rail_rect(&self, handle: Control) -> Option<Rect> {
        let mut rect = None;
        self.nav(|c, r| {
            if c == handle {
                rect = Some(r)
            }
        });
        rect
    }

    fn lift(&self, nav: &Navigation, keyboard: bool, now: u64) -> Option<Drag> {
        let handle = if keyboard {
            self.focus.focused?
        } else {
            self.hit()?
        };
        let r = self.rail_rect(handle)?;
        let start = if keyboard { (r.x, r.y) } else { self.pointer? };
        let sort = self.suggestions.allowed("manageChannels");
        let source = match handle {
            Occupant(i, n) => {
                let v = self.voice.as_ref()?;
                let person = v.members.get(&v.rooms.get(i)?.id)?.get(n)?;
                if person.user_id != self.shell.me_id
                    && !self.suggestions.allowed("moderateMembers")
                {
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
            Group(i) if sort => Source::Section(nav.section(i)?),
            Voice(_) | Channel(_) if sort => Source::Room(nav.room(handle)?),
            _ => return None,
        };
        Some(Drag {
            start,
            source,
            offset: start.1 - r.y,
            handle,
            tick: now,
            active: keyboard,
            keys: if keyboard {
                Some(self.keys(nav, handle)?)
            } else {
                None
            },
        })
    }

    fn destination(&self, nav: &Navigation, drag: &Drag) -> Option<Destination> {
        let source = &drag.source;
        let (c, mut r, after) = if let Some(keys) = &drag.keys {
            let (c, after) = keys.slots[keys.index];
            (c, self.rail_rect(c)?, after)
        } else {
            let (c, r) = self.rail_at()?;
            let height = if matches!(c, Voice(_)) { 32 } else { r.height };
            (c, r, self.pointer?.1 - r.y >= height as i32 / 2)
        };
        if matches!(c, Voice(_)) {
            r.height = 32;
        }

        let line = Rect::new(
            r.x,
            r.y + if after { r.height as i32 - 1 } else { 0 },
            r.width,
            2,
        );
        let order = |index, target| {
            DropAction::Submit(Request::Order(Some(Change {
                index,
                target,
                seen: nav.layout.clone(),
            })))
        };
        let sort = self.suggestions.allowed("manageChannels");
        match *source {
            Source::Section(i) if sort => {
                let Group(n) = c else {
                    return None;
                };
                let other = nav.section(n)?;
                if i == other || (after && other + 1 == i) || (!after && i + 1 == other) {
                    return None;
                }
                Some(Destination {
                    mark: line,
                    action: order(i, Target::SectionBeside { other, after }),
                })
            }
            Source::Room(i) if sort => {
                let room = nav.layout.rooms.get(i)?;
                let (target, mark) = if let Group(n) = c {
                    let section = match &nav.groups[n].key {
                        SectionKey::Section(id) => Some(id.clone()),
                        SectionKey::Text if room.kind == "text" => None,
                        SectionKey::Voice if room.kind == "voice" => None,
                        _ => return None,
                    };
                    if room.section_id == section {
                        return None;
                    }
                    (Target::Section(section), r)
                } else {
                    let other = nav.room(c)?;
                    let dest = &nav.layout.rooms[other];
                    if i == other || room.kind != dest.kind {
                        return None;
                    }
                    if room.section_id == dest.section_id
                        && (after == (other < i))
                        && !nav.layout.rooms[i.min(other) + 1..i.max(other)]
                            .iter()
                            .any(|r| r.kind == room.kind && r.section_id == room.section_id)
                    {
                        return None;
                    }
                    (Target::Beside { other, after }, line)
                };
                Some(Destination {
                    mark,
                    action: order(i, target),
                })
            }
            Source::Person(i, ref member) => {
                let Voice(j) = c else {
                    return None;
                };
                if i == j {
                    return None;
                }
                let v = self.voice.as_ref()?;
                let from = v.rooms.get(i)?;
                let to = v.rooms.get(j)?;
                if nav.layout.rooms[nav.room(Voice(i))?].id != from.id
                    || nav.layout.rooms[nav.room(c)?].id != to.id
                {
                    return None;
                }
                v.members.get(&from.id)?.iter().find(|p| {
                    p.user_id == member.user_id && p.display_name == member.display_name
                })?;
                let action = if member.user_id == self.shell.me_id {
                    let limit = nav.layout.rooms[nav.room(c)?].user_limit;
                    if limit > 0
                        && v.members
                            .get(&to.id)
                            .is_some_and(|group| group.len() >= limit)
                    {
                        return None;
                    }
                    DropAction::Join(j)
                } else if self.suggestions.allowed("moderateMembers") {
                    let channel = |room: &RoomInfo| people::Channel {
                        id: room.id.clone(),
                        name: room.name.clone(),
                    };
                    DropAction::Submit(Request::VoiceMembers(Some(Box::new(people::Change {
                        member: member.clone(),
                        from: channel(from),
                        to: Some(channel(to)),
                    }))))
                } else {
                    return None;
                };
                Some(Destination { mark: r, action })
            }
            _ => None,
        }
    }

    // Each list contributes one slot before each remaining item and one at
    // its end. The source itself represents the unchanged position.
    fn keys(&self, nav: &Navigation, handle: Control) -> Option<Keys> {
        let mut slots = vec![];
        let source = match handle {
            Occupant(i, _) => Voice(i),
            _ => handle,
        };
        for (i, g) in nav.groups.iter().enumerate() {
            let closed = self.shell.collapsed.contains(&i);
            match handle {
                Group(n) if nav.section(i).is_some() => slots.push((Group(i), i > n)),
                Occupant(..) if !closed => slots.extend(
                    g.rows
                        .iter()
                        .filter(|(c, _)| matches!(c, Voice(_)))
                        .map(|&(c, _)| (c, false)),
                ),
                Channel(_) | Voice(_) => {
                    let text = matches!(handle, Channel(_));
                    if matches!(g.key, SectionKey::Text) && !text
                        || matches!(g.key, SectionKey::Voice) && text
                    {
                        continue;
                    }
                    let rows: Vec<_> = g
                        .rows
                        .iter()
                        .map(|&(c, _)| c)
                        .filter(|c| matches!(c, Channel(_)) == text)
                        .collect();
                    if closed || rows.is_empty() {
                        slots.push((Group(i), false));
                    } else if let Some(at) = rows.iter().position(|c| *c == source) {
                        slots.extend(rows.iter().enumerate().map(|(n, &c)| (c, n > at)));
                    } else {
                        slots.extend(rows.iter().map(|&c| (c, false)));
                        slots.push((*rows.last()?, true));
                    }
                }
                _ => {}
            }
        }
        let index = slots.iter().position(|&(c, _)| c == source)?;
        Some(Keys { slots, index })
    }

    pub fn rail_key_focus(&self) -> bool {
        self.shell.navigation.as_ref().is_some_and(|nav| {
            nav.drag.is_some()
                || matches!(
                    self.focus.focused,
                    Some(Channel(_) | Group(_) | Voice(_) | Occupant(..))
                )
        }) && !self.overlay()
            && !self.tools.is_open()
            && !self.appearance.open
            && !self.social.open
            && (self.geometry.viewport.x > 0 || self.shell.drawer)
    }

    pub(crate) fn drag_hint(&self) -> bool {
        self.rail_key_focus()
            && !self.dragging_rail()
            && self
                .shell
                .navigation
                .as_ref()
                .is_some_and(|nav| self.lift(nav, true, 0).is_some())
    }

    pub fn rail_drag_status(&self) -> Option<String> {
        let nav = self.shell.navigation.as_ref()?;
        let d = nav.drag.as_ref().filter(|d| d.active)?;
        let name = match &d.source {
            Source::Room(i) => &nav.layout.rooms[*i].name,
            Source::Section(i) => &nav.layout.sections[*i].name,
            Source::Person(_, m) => &m.display_name,
        };
        let verb = tr!("Przenoszenie", "Moving", "Verschieben");
        if let Some(k) = &d.keys {
            let (c, after) = k.slots[k.index];
            let target = match c {
                Group(i) => nav.title(i),
                _ => &nav.layout.rooms[nav.room(c)?].name,
            };
            let relation = if matches!(d.source, Source::Person(..))
                || matches!((&d.source, c), (Source::Room(_), Group(_)))
            {
                tr!("do", "to", "nach")
            } else if after {
                tr!("za", "after", "nach")
            } else {
                tr!("przed", "before", "vor")
            };
            if c != d.handle && !matches!(d.handle,Occupant(i,_) if c==Voice(i)) {
                return Some(format!("{name} → {relation} {target}"));
            }
        }
        Some(format!("{verb} · {name}"))
    }

    pub(crate) fn cancel_rail_drag(&mut self) {
        if let Some(nav) = &mut self.shell.navigation {
            if nav.drag.as_ref().is_some_and(|d| d.active) {
                self.focus.focused = None;
            }
            nav.drag = None;
        }
        self.focus.pressed = None;
    }

    pub(super) fn reveal_rail(&mut self, c: Control) {
        let Some(r) = self.rail_rect(c) else { return };
        let rail = self.geometry.rail;
        let delta = if r.y < rail.y {
            r.y - rail.y
        } else {
            (r.y + r.height.min(32) as i32 - rail.y - rail.height as i32).max(0)
        };
        self.shell.rail_y = (self.shell.rail_y + delta).max(0);
    }

    pub(crate) fn rail_tick(&mut self, now: u64) -> bool {
        self.launcher_tick(now) | self.drag_tick(now) | self.rail_motion_tick(now)
    }
    fn drag_tick(&mut self, now: u64) -> bool {
        let Some(d) = self
            .shell
            .navigation
            .as_ref()
            .and_then(|n| n.drag.as_ref())
            .filter(|d| d.active && d.keys.is_none())
        else {
            return false;
        };
        let Some((x, y)) = self.pointer else {
            return false;
        };
        let r = self.geometry.rail;
        let band = (r.height as i32 / 5).clamp(1, 72);
        if x < r.x || x >= r.x + r.width as i32 {
            return false;
        }
        let distance = (y - r.y - r.height as i32 + band).max(0) - (r.y + band - y).max(0);
        let speed = distance.clamp(-band, band) * 14 / band;
        let speed = if speed == 0 { distance.signum() } else { speed };
        let frames = (now.saturating_sub(d.tick) / 16).min(4);
        let old = self.shell.rail_y;
        let max = (self.nav(|_, _| {}) - r.height as i32).max(0);
        let next = (old + speed * frames as i32).clamp(0, max);
        if frames > 0 {
            self.shell
                .navigation
                .as_mut()
                .unwrap()
                .drag
                .as_mut()
                .unwrap()
                .tick = now;
        }
        self.shell.rail_y = next;
        old != next || speed < 0 && next > 0 || speed > 0 && next < max
    }

    pub(crate) fn rail_drag(&mut self, e: &Event, now: u64) -> bool {
        self.rail_note_input(e);
        if self.channel_menu_event(e) || self.launcher_event(e) {
            return true;
        }
        let Some(nav) = &self.shell.navigation else {
            return false;
        };
        self.shell.drag_result = None;
        let space = matches!(e,Event::Text(s) if s==" ");
        let Some(d) = nav.drag.as_ref() else {
            let keyboard = space
                || matches!(e, Event::Key(Key::Enter))
                    && matches!(self.focus.focused, Some(Occupant(..)));
            if matches!(e, Event::Down) || keyboard && self.rail_key_focus() {
                let Some(d) = self.lift(nav, keyboard, now) else {
                    return false;
                };
                self.shell.navigation.as_mut().unwrap().drag = Some(d);
                if keyboard {
                    self.focus.hovered = None;
                }
                return keyboard;
            }
            return false;
        };
        let keyboard = d.keys.is_some();
        let handle = d.handle;
        match e {
            Event::Move(x, y) if !keyboard => {
                if !d.active && x.abs_diff(d.start.0).max(y.abs_diff(d.start.1)) < 5 {
                    return false;
                }
                let d = self
                    .shell
                    .navigation
                    .as_mut()
                    .unwrap()
                    .drag
                    .as_mut()
                    .unwrap();
                if !d.active {
                    d.tick = now;
                }
                d.active = true;
                self.focus.pressed = None;
                self.focus.hovered = None;
                self.pointer = Some((*x, *y));
                true
            }
            Event::Key(Key::Up | Key::Down) if keyboard => {
                let k = self
                    .shell
                    .navigation
                    .as_mut()
                    .unwrap()
                    .drag
                    .as_mut()
                    .unwrap()
                    .keys
                    .as_mut()
                    .unwrap();
                k.index = if matches!(e, Event::Key(Key::Up)) {
                    k.index.saturating_sub(1)
                } else {
                    (k.index + 1).min(k.slots.len() - 1)
                };
                let c = k.slots[k.index].0;
                self.reveal_rail(c);
                true
            }
            Event::Move(..) | Event::Leave if keyboard => false,
            Event::Scroll(delta) if !keyboard && d.active => {
                let max = (self.nav(|_, _| {}) - self.geometry.rail.height as i32).max(0);
                self.shell.rail_y = i64::from(self.shell.rail_y)
                    .saturating_add(*delta)
                    .clamp(0, i64::from(max)) as i32;
                true
            }
            _ => {
                let drop = if keyboard {
                    space || matches!(e, Event::Key(Key::Enter) | Event::Tab { .. })
                } else {
                    matches!(e, Event::Up)
                };
                if !drop
                    && !matches!(
                        e,
                        Event::Key(Key::Escape)
                            | Event::Leave
                            | Event::Blur
                            | Event::Down
                            | Event::Tab { .. }
                    )
                {
                    return d.active;
                }
                let active = d.active;
                let dest = if active && drop {
                    self.destination(nav, d)
                } else {
                    None
                };
                self.shell.navigation.as_mut().unwrap().drag = None;
                if !active {
                    return false;
                }
                self.focus.pressed = None;
                if keyboard {
                    self.focus.focused = Some(handle);
                    self.reveal_rail(handle);
                }
                self.shell.drag_result = Some(if dest.is_some() {
                    tr!(
                        "Zlecono przeniesienie",
                        "Move requested",
                        "Verschieben angefordert"
                    )
                } else {
                    tr!(
                        "Anulowano przenoszenie",
                        "Move cancelled",
                        "Verschieben abgebrochen"
                    )
                });
                if let Some(dest) = dest {
                    match dest.action {
                        DropAction::Join(i) => self.activate(Voice(i)),
                        DropAction::Submit(req) => self.submit_rail_move(req),
                    }
                }
                self.refresh();
                !matches!(e, Event::Blur | Event::Leave)
            }
        }
    }
    fn span(&self, c: Control) -> Option<Rect> {
        let mut r = self.rail_rect(c)?;
        match c {
            Channel(i) => r.height += self.threads.count(i) as u32 * 44,
            Group(i) => {
                let bottom = self.rail_rect(Group(i + 1)).map_or_else(
                    || self.geometry.rail.y - self.shell.rail_y + self.nav(|_, _| {}) - 12,
                    |next| next.y,
                );
                r.height = (bottom - r.y).max(0) as u32;
            }
            _ => {}
        }
        Some(r)
    }

    pub(crate) fn shifted_rail(&self, list: &[(Control, Rect)]) -> Option<Preview> {
        let nav = self.shell.navigation.as_ref()?;
        let d = nav.drag.as_ref().filter(|d| d.active)?;
        if matches!(d.source, Source::Person(..)) {
            return None;
        }
        let source = self.span(d.handle)?;
        let h = source.height as i32;
        let mut slot = source.y;
        let mut gap = h;
        if let Some(dest) = self.destination(nav, d) {
            slot = dest.mark.y;
            if dest.mark.height > 2 {
                slot += 26;
                if self.shell.collapsed.iter().any(|i| {
                    self.rail_rect(Group(*i))
                        .is_some_and(|r| r.y == dest.mark.y)
                }) {
                    gap = 0;
                }
            } else {
                let target = if let Some(k) = &d.keys {
                    k.slots[k.index].0
                } else {
                    self.rail_at()?.0
                };
                let r = self.span(target)?;
                if slot != r.y {
                    slot = r.y + r.height as i32;
                }
            }
        }
        let landing = slot - if slot > source.y { h } else { 0 };
        let top = if d.keys.is_some() || self.images.reduce {
            landing
        } else {
            self.pointer?.1 - d.offset
        };
        let mut rows = vec![];
        let mut carried = vec![];
        for &(c, mut r) in list {
            if !matches!(
                c,
                Group(_)
                    | Channel(_)
                    | Voice(_)
                    | ThreadList(_)
                    | ThreadRow(..)
                    | Level(_)
                    | Occupant(..)
                    | RailSettings(Some(_))
            ) {
                rows.push((c, r));
                continue;
            }
            if (source.y..source.y + h).contains(&r.y) {
                r.y += top - source.y;
                carried.push((c, r));
            } else {
                r.y += if r.y >= slot { gap } else { 0 } - if r.y >= source.y + h { h } else { 0 };
                if r.intersection(self.geometry.rail).is_some() {
                    rows.push((c, r));
                }
            }
        }
        rows.extend(carried);
        Some(Preview {
            rows,
            rect: Rect::new(source.x, top, source.width, source.height),
            handle: d.handle,
            keyboard: d.keys.is_some(),
        })
    }

    pub(crate) fn dragging_rail(&self) -> bool {
        self.shell
            .navigation
            .as_ref()
            .and_then(|n| n.drag.as_ref())
            .is_some_and(|d| d.active)
    }

    pub(crate) fn paint_rail_drag(&self, s: &mut Surface) {
        let Some(nav) = &self.shell.navigation else {
            return;
        };
        let Some(d) = nav.drag.as_ref().filter(|d| d.active) else {
            return;
        };
        let rail = self.geometry.rail;
        s.with_clip(rail, |s| {
            if let Source::Person(_, m) = &d.source {
                let dest = self.destination(nav, d);
                if let Some(dest) = &dest {
                    s.border(dest.mark, 6, 2, LILAC);
                }
                let y = if d.keys.is_some() || self.images.reduce {
                    dest.map(|d| d.mark.y + 32)
                        .or_else(|| self.rail_rect(d.handle).map(|r| r.y))
                } else {
                    self.pointer.map(|p| p.1 - d.offset)
                };
                if let Some(y) = y {
                    let r = Rect::new(rail.x + 36, y, rail.width.saturating_sub(44), 30);
                    s.rounded(r, 6, SOFT);
                    view::label(
                        s,
                        r.x + 8,
                        y + centred(13, r.height),
                        r.x + r.width as i32 - 8,
                        &m.display_name,
                        13,
                        INK,
                    );
                }
            }
        });
        if d.keys.is_some()
            && let Some(status) = self.rail_drag_status()
        {
            let y = rail.y + rail.height as i32;
            s.fill(Rect::new(rail.x, y, rail.width, 64), PANEL);
            view::label(
                s,
                rail.x + 10,
                y + 9,
                rail.x + rail.width as i32 - 8,
                &status,
                12,
                LILAC,
            );
            view::label(
                s,
                rail.x + 10,
                y + 30,
                rail.x + rail.width as i32 - 8,
                tr!(
                    "↑↓ · Enter przenieś · Esc anuluj",
                    "↑↓ · Enter drop · Esc cancel",
                    "↑↓ · Enter ablegen · Esc abbrechen"
                ),
                12,
                BODY,
            );
        }
    }
}
