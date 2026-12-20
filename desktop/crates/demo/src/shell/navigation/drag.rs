use super::*;
use stellarr_client::chat_ops::admin::{
    Request,
    order::{Change, Target},
    voice_members as people,
};

pub(super) struct Drag {
    start: (i32, i32),
    active: bool,
    source: Source,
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
    fn room(&self, c: Control) -> Option<usize> {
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
            if r.contains(x, y) && !matches!(c, Level(_)) {
                row = Some((c, r))
            }
        });
        row
    }

    fn lift(&self, nav: &Navigation) -> Option<Drag> {
        let start = self.pointer?;
        if matches!(self.hit(), Some(RailSettings(_) | Level(_))) {
            return None;
        }
        let (c, r) = self.rail_at()?;
        let sort = self.suggestions.allowed("manageChannels");
        let source = match c {
            Voice(i) if start.1 >= r.y + 32 => {
                let v = self.voice.as_ref()?;
                if start.1 < r.y + 34 {
                    return None;
                }
                let n = ((start.1 - r.y - 34) / 30) as usize;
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
            Voice(_) | Channel(_) if sort => Source::Room(nav.room(c)?),
            _ => return None,
        };
        Some(Drag {
            start,
            source,
            active: false,
        })
    }

    fn destination(&self, nav: &Navigation, source: &Source) -> Option<Destination> {
        let (c, mut r) = self.rail_at()?;
        if matches!(c, Voice(_)) {
            r.height = 32;
        }
        let after = self.pointer?.1 - r.y >= r.height as i32 / 2;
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

    pub(crate) fn paint_rail_drag(&self, s: &mut Surface) {
        let Some(nav) = &self.shell.navigation else {
            return;
        };
        let Some(drag) = nav.drag.as_ref().filter(|d| d.active) else {
            return;
        };
        if let Some(dest) = self.destination(nav, &drag.source) {
            s.with_clip(self.geometry.rail, |s| {
                if dest.mark.height == 2 {
                    s.fill(dest.mark, LILAC)
                } else {
                    s.border(dest.mark, 6, 2, LILAC)
                }
            });
        }
    }

    pub(crate) fn rail_drag(&mut self, e: &Event) -> bool {
        let Some(nav) = &self.shell.navigation else {
            return false;
        };
        if matches!(e, Event::Down) {
            let drag = self.lift(nav);
            self.shell.navigation.as_mut().unwrap().drag = drag;
            return false;
        }
        let Some(drag) = nav.drag.as_ref() else {
            return false;
        };
        match *e {
            Event::Move(x, y) => {
                if !drag.active && x.abs_diff(drag.start.0).max(y.abs_diff(drag.start.1)) < 5 {
                    return false;
                }
                self.shell
                    .navigation
                    .as_mut()
                    .unwrap()
                    .drag
                    .as_mut()
                    .unwrap()
                    .active = true;
                self.focus.pressed = None;
                self.pointer = Some((x, y));
                self.refresh();
                true
            }
            Event::Up
            | Event::Blur
            | Event::Leave
            | Event::Key(Key::Escape)
            | Event::Tab { .. } => {
                let drag = self.shell.navigation.as_mut().unwrap().drag.take().unwrap();
                if !drag.active {
                    return false;
                }
                self.focus.pressed = None;
                if matches!(e, Event::Up)
                    && let Some(dest) =
                        self.destination(self.shell.navigation.as_ref().unwrap(), &drag.source)
                {
                    match dest.action {
                        DropAction::Join(i) => self.activate(Voice(i)),
                        DropAction::Submit(req) => self.submit_rail_move(req),
                    }
                }
                !matches!(e, Event::Blur | Event::Leave | Event::Tab { .. })
            }
            _ => false,
        }
    }
}
