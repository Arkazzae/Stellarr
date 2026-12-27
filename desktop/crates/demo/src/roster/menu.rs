//! The member menu: what a right click, the menu key or a row's dots button
//! offers for one person, in the order and groups of the web `UserMenu`.
//! Entries are rebuilt from live state for every frame and again before an
//! item runs, so a member who left or a right that was withdrawn never acts.
use super::*;
use crate::context_menu::{Entry, Part, Place};
use crate::controls::{Place as Kind, Range, State};
use stellarr_client::social::Op as SocialOp;
use stellarr_ui::text::LineBox;

/// Where the menu was raised. It decides the groups on offer and where focus
/// returns: the rail and the call stage carry no friendship items.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Origin {
    /// A roster row, or its dots button when `more` is set.
    Row { more: bool },
    /// A participant under a voice room in the rail.
    Seat,
    /// A message author's name or face.
    Author,
    /// A participant tile on the call stage.
    Tile,
    /// The three dots on an event's card; the menu is the event's.
    Event,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Item {
    Profile,
    Message,
    AddFriend,
    RemoveFriend,
    Unblock,
    Block,
    KickChannel,
    Kick,
    Ban,
    CopyId,
    EditEvent,
    CancelEvent,
}
impl Item {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Item::Profile => web!("common.profile"),
            Item::Message => web!("common.message"),
            Item::AddFriend => web!("common.addFriend"),
            Item::RemoveFriend => web!("common.removeFriend"),
            Item::Unblock => web!("common.unblock"),
            Item::Block => web!("common.block"),
            Item::KickChannel => web!("common.kickFromChannel"),
            Item::Kick => web!("common.kickFromServer"),
            Item::Ban => web!("common.ban"),
            Item::CopyId => web!("common.copyId"),
            Item::EditEvent => web!("event.edit"),
            Item::CancelEvent => web!("event.cancel"),
        }
    }
    fn icon(self) -> &'static str {
        match self {
            Item::Profile => "medal",
            Item::Message => "send",
            Item::Unblock => "tick",
            Item::AddFriend | Item::RemoveFriend => "userAdd",
            Item::Block | Item::Ban => "ban",
            Item::KickChannel | Item::Kick => "signout",
            Item::CopyId => "clipboard",
            Item::EditEvent => "edit",
            Item::CancelEvent => "trash",
        }
    }
    fn danger(self) -> bool {
        matches!(
            self,
            Item::Block | Item::KickChannel | Item::Kick | Item::Ban | Item::CancelEvent
        )
    }
    fn entry(self) -> Entry<'static> {
        Entry {
            icon: Some(self.icon()),
            label: self.label(),
            danger: self.danger(),
            ..Entry::default()
        }
    }
}

/// One keyboard stop: the local volume strip, a switch under it or an action.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Slot {
    Volume,
    /// The web's per-person noise gate.
    Gate,
    /// The web's per-person noise removal.
    Suppression,
    Item(Item),
}

/// How loud somebody is heard, in per cent.
const LEVELS: Range = Range {
    min: 0,
    max: 200,
    step: 5,
};
/// A switch row under the volume, as the web's `.ctx-gate`: a rule 8 px
/// down and 8 px above the row's 26 px switch.
const SWITCH_ROW: u32 = 8 + 1 + 8 + 26;
/// A row's switch, with the 9 px of extra reach above and below that the
/// web gives it on a touch screen (`--ui-switch-hit-inset`).
fn menu_switch_hit(row: Rect, coarse: bool) -> Rect {
    let reach = if coarse { 9 } else { 0 };
    Rect::new(
        row.x + row.width as i32 - 9 - 44,
        row.y + 17 - reach,
        44,
        26 + 2 * reach as u32,
    )
}

pub(crate) struct Menu {
    pub(crate) id: String,
    pub(crate) origin: Origin,
    anchor: Rect,
    pub(crate) at: (i32, i32),
    pub(crate) cursor: Slot,
    /// The action that is lit: the one the pointer or the keys were on last,
    /// the first until then. A control above it has the keyboard beside it.
    lit: Option<Slot>,
    pressed: Option<Slot>,
    sliding: bool,
}

pub(crate) struct Layout {
    pub rect: Rect,
    place: Place,
    /// Rows in paint order; `None` is a rule between groups.
    pub rows: Vec<(Rect, Option<Slot>)>,
    pub track: Option<Rect>,
}

impl Menu {
    /// The pointer holds its volume.
    pub(crate) fn slides(&self) -> bool {
        self.sliding
    }
}

impl ChatScene {
    pub fn set_developer_mode(&mut self, on: bool) {
        self.shell.developer = on
    }
    pub(crate) fn may(&self, key: &str) -> bool {
        self.suggestions.allowed(key) || self.suggestions.allowed("administrator")
    }
    pub(crate) fn menu_for(&self, id: &str) -> bool {
        self.shell.menu.as_ref().is_some_and(|m| m.id == id)
    }
    /// The voice room someone occupies, with their name as the seat lists it.
    pub(crate) fn seat_of(&self, id: &str) -> Option<(usize, &stellarr_client::voice::Member)> {
        let v = self.voice.as_ref()?;
        v.rooms.iter().enumerate().find_map(|(i, room)| {
            let m = v.members.get(&room.id)?.iter().find(|m| m.user_id == id)?;
            Some((i, m))
        })
    }
    pub(crate) fn person_name(&self, id: &str) -> Option<&str> {
        self.shell
            .members
            .iter()
            .find(|m| m.id == id)
            .map(|m| m.display_name.as_str())
            .or_else(|| self.seat_of(id).map(|(_, m)| m.display_name.as_str()))
    }

    /// Whether `item` may run against `id` right now, from `origin`.
    pub(crate) fn offers(&self, id: &str, origin: Origin, item: Item) -> bool {
        let me = id == self.shell.me_id;
        let member = self.shell.members.iter().find(|m| m.id == id);
        let list = &self.social.list;
        let blocked = list.blocked.iter().any(|u| u.id == id);
        let friend = list.friends.iter().any(|f| f.user.id == id);
        let pending = list.requests.iter().any(|r| r.user.id == id);
        // Friendship items belong to the roster, as on web; the rail, authors
        // and the stage share the generic member menu.
        let social = matches!(origin, Origin::Row { .. }) && !me;
        let staff = !me && origin != Origin::Tile;
        self.live.is_some()
            && match item {
                // The other person of a private call may share no server
                // with you.
                Item::Profile => {
                    member.is_some() || origin == Origin::Tile && self.social.user(id).is_some()
                }
                Item::Message => member.is_some() && !me && origin != Origin::Tile,
                Item::Unblock => social && blocked,
                Item::RemoveFriend => social && !blocked && friend,
                Item::AddFriend => {
                    social
                        && !blocked
                        && !friend
                        && !pending
                        && member.is_some_and(|m| !m.username.is_empty())
                }
                Item::Block => social && member.is_some() && !blocked,
                Item::KickChannel => {
                    staff && self.may("moderateMembers") && self.seat_of(id).is_some()
                }
                Item::Kick => staff && member.is_some() && self.may("moderateMembers"),
                Item::Ban => staff && member.is_some() && self.may("manageBans"),
                Item::CopyId => {
                    self.shell.developer
                        && origin != Origin::Tile
                        && (member.is_some() || self.seat_of(id).is_some())
                }
                Item::EditEvent | Item::CancelEvent => {
                    origin == Origin::Event && self.manages_event(id)
                }
            }
    }

    /// Items with their rules, as the web menu groups them: who they are and
    /// talking to them; one friendship item and block; the removals; the ID.
    /// Rules left at an edge or doubled are dropped.
    pub(crate) fn menu_entries(&self, id: &str, origin: Origin) -> Vec<Option<Item>> {
        use Item::*;
        if self.roster_bot(id) {
            return vec![Some(Profile)];
        }
        let has = |item| self.offers(id, origin, item);
        let mut out = vec![];
        out.extend([Profile, Message].into_iter().filter(|&i| has(i)).map(Some));
        if let Some(f) = [Unblock, RemoveFriend, AddFriend]
            .into_iter()
            .find(|&i| has(i))
        {
            out.extend([None, Some(f)]);
        }
        if has(Block) {
            out.push(Some(Block));
        }
        let removal: Vec<_> = [KickChannel, Kick]
            .into_iter()
            .filter(|&i| has(i))
            .collect();
        if !removal.is_empty() {
            out.push(None);
            out.extend(removal.into_iter().map(Some));
        }
        if has(Ban) {
            out.push(Some(Ban));
        }
        if has(CopyId) {
            out.extend([None, Some(CopyId)]);
        }
        let event = [EditEvent, CancelEvent].into_iter();
        out.extend(event.filter(|&i| has(i)).map(Some));
        let mut kept: Vec<Option<Item>> = Vec::with_capacity(out.len());
        for entry in out {
            if entry.is_some() || kept.last().is_some_and(Option::is_some) {
                kept.push(entry);
            }
        }
        if kept.last() == Some(&None) {
            kept.pop();
        }
        kept
    }
    /// The receiver level of someone else in the current call.
    pub(crate) fn menu_volume(&self, id: &str) -> Option<u8> {
        let v = self.voice.as_ref()?;
        (self.live.is_some()
            && id != self.shell.me_id
            && v.participants().iter().any(|m| m.user_id == id))
        .then(|| v.level(id))
    }
    pub(crate) fn menu_slots(&self, id: &str, origin: Origin) -> Vec<Slot> {
        if self.roster_bot(id) {
            let mut slots = vec![];
            if self.menu_volume(id).is_some() {
                slots.push(Slot::Volume);
            }
            slots.push(Slot::Item(Item::Profile));
            return slots;
        }
        let audio = self
            .menu_volume(id)
            .map(|_| [Slot::Volume, Slot::Gate, Slot::Suppression]);
        audio
            .into_iter()
            .flatten()
            .chain(
                self.menu_entries(id, origin)
                    .into_iter()
                    .flatten()
                    .map(Slot::Item),
            )
            .collect()
    }

    fn menu_touch(&self) -> bool {
        self.shell.coarse || self.geometry.w < 768
    }
    pub(crate) fn menu_layout(&self, menu: &Menu) -> Option<Layout> {
        let g = &self.geometry;
        let entries = self.menu_entries(&menu.id, menu.origin);
        let volume = self.menu_volume(&menu.id).is_some();
        if entries.is_empty() && !volume {
            return None;
        }
        let slider_h: u32 = if self.menu_touch() { 44 } else { 20 };
        let head_h = 7 + 18 + 6 + slider_h;
        // The strip's own rows, the last with the 8 px under them.
        let mut slots = vec![];
        let mut parts = vec![];
        if volume {
            slots.extend([Slot::Volume, Slot::Gate, Slot::Suppression].map(Some));
            parts.extend([head_h, SWITCH_ROW, SWITCH_ROW + 8].map(Part::Own));
            if !entries.is_empty() {
                slots.push(None);
                parts.push(Part::Rule);
            }
        }
        parts.extend(entries.iter().map(|e| match e {
            Some(_) => Part::Item,
            None => Part::Rule,
        }));
        let items = entries.iter().flatten();
        let wide = items.map(|i| i.entry().width()).max().unwrap_or(0);
        let wide = if volume { wide.max(224) } else { wide };
        slots.extend(entries.into_iter().map(|e| e.map(Slot::Item)));
        // In a window shorter than the menu the rows scroll to keep the
        // cursor in view; paint and hits stay inside the menu.
        let place = Place::new((g.w, g.h), self.shell.coarse, menu.at, wide, parts);
        let lit = slots.iter().position(|s| *s == Some(menu.cursor));
        let scroll = lit.map_or(0, |k| place.showing(k));
        let place = place.scrolled(scroll);
        let track = volume.then(|| {
            let r = place.rows[0];
            Rect::new(r.x + 9, r.y + 31, r.width.saturating_sub(18), slider_h)
        });
        Some(Layout {
            rect: place.card,
            rows: place.rows.iter().copied().zip(slots).collect(),
            place,
            track,
        })
    }

    /// Opens the menu for `id`. The call stage raises it with `Origin::Tile`
    /// and the tile's rect; a pointer inside `anchor` places it at the pointer,
    /// otherwise it hangs below the anchor as a keyboard-raised menu would.
    pub(crate) fn member_menu(&mut self, id: &str, origin: Origin, anchor: Rect) -> bool {
        let at = self
            .pointer
            .filter(|&(x, y)| anchor.contains(x, y))
            .unwrap_or(if matches!(origin, Origin::Row { more: true }) {
                (
                    anchor.x + anchor.width as i32,
                    anchor.y + anchor.height as i32 + 4,
                )
            } else {
                (anchor.x + 8, anchor.y + anchor.height as i32)
            });
        let slots = self.menu_slots(id, origin);
        let Some(&cursor) = slots.first() else {
            return false;
        };
        let lit = slots.into_iter().find(|s| matches!(s, Slot::Item(_)));
        if self.shell.card.is_some() {
            self.clear_profile_input();
        }
        self.focus.pressed = None;
        self.shell.menu = Some(Menu {
            id: id.into(),
            origin,
            anchor,
            at,
            cursor,
            lit,
            pressed: None,
            sliding: false,
        });
        self.leave_page();
        true
    }
    /// The menu of event `id`, from the dots at `anchor` on its card.
    pub(crate) fn event_menu(&mut self, id: &str, anchor: Rect) {
        self.member_menu(id, Origin::Event, anchor);
        if let Some(menu) = &mut self.shell.menu {
            let Rect { width, height, .. } = anchor;
            menu.at = (anchor.x + width as i32, anchor.y + height as i32);
        }
    }
    /// Whether somebody's tile on the call stage has a menu: their volume, or
    /// their profile. A private call gives you none on your own.
    pub(crate) fn has_tile_menu(&self, id: &str) -> bool {
        let direct = self.voice.as_ref().is_some_and(|v| v.direct().is_some());
        !(direct && id == self.shell.me_id)
            && (self.menu_volume(id).is_some() || self.offers(id, Origin::Tile, Item::Profile))
    }
    /// Entry point for the call stage: the menu of a participant tile.
    pub(crate) fn tile_menu(&mut self, id: &str, anchor: Rect) -> bool {
        self.member_menu(id, Origin::Tile, anchor)
    }
    /// The same menu from the tile's "more" button at `anchor`: it hangs off
    /// the button's lower right corner wherever the pointer is.
    pub(crate) fn tile_menu_under(&mut self, id: &str, anchor: Rect) {
        self.member_menu(id, Origin::Tile, anchor);
        if let Some(menu) = &mut self.shell.menu {
            let Rect { width, height, .. } = anchor;
            menu.at = (anchor.x + width as i32, anchor.y + height as i32 + 4);
        }
    }
    pub(crate) fn raise_row_menu(&mut self, i: usize, more: bool) {
        let control = if more {
            Control::PersonMore(i)
        } else {
            Control::Person(i)
        };
        let Some((_, r)) = self.controls().into_iter().find(|(c, _)| *c == control) else {
            return;
        };
        if let Some(id) = self.shell.members.get(i).map(|m| m.id.clone()) {
            self.member_menu(&id, Origin::Row { more }, r);
        }
    }
    pub(crate) fn can_raise(&self) -> bool {
        self.live.is_some()
            && self.shell.menu.is_none()
            && self.shell.card.is_none()
            && !self.tools.is_open()
            && !self.emoji.is_open()
            && !self.gifs.open()
            && !self.suggesting()
            && !self.gallery_open()
            && !self.dragging_rail()
            && !self.social.open
            && !self.appearance.open
            && !self.stage_fullscreen()
            && !self.shell.share_warning
    }
    /// Right click at the pointer or the menu key on the focused control.
    pub(crate) fn raise_menu(&mut self, e: &Event) -> bool {
        use Control::*;
        let keyboard = match e {
            Event::Secondary => false,
            Event::Key(Key::Menu) => true,
            _ => return false,
        };
        if !self.can_raise() {
            return false;
        }
        let target = if keyboard {
            self.focus.focused
        } else {
            self.hit()
        };
        let mini = self.geometry.roster.width == 60;
        let (id, origin, control) = match target {
            Some(c @ (Person(i) | PersonMore(i))) if !mini => {
                let Some(m) = self.shell.members.get(i) else {
                    return false;
                };
                let more = matches!(c, PersonMore(_));
                (m.id.clone(), Origin::Row { more }, c)
            }
            Some(RowAt(i)) if !keyboard => {
                let Some(anchor) = self.author_target(i) else {
                    return false;
                };
                let row = &self.room().messages[i];
                if row.tag().is_some() {
                    return false;
                }
                let Some(id) = row.remote.as_ref().map(|m| m.author_id.clone()) else {
                    return false;
                };
                return self.member_menu(&id, Origin::Author, anchor);
            }
            _ => return false,
        };
        let Some((_, anchor)) = self.controls().into_iter().find(|(c, _)| *c == control) else {
            return false;
        };
        if keyboard {
            self.pointer = None;
        }
        self.member_menu(&id, origin, anchor)
    }
    pub(crate) fn drop_stale_menu(&mut self) {
        if let Some(m) = &self.shell.menu
            && self.menu_slots(&m.id, m.origin).is_empty()
        {
            self.shell.menu = None;
        }
    }
    /// Focus goes back to the row the menu came from, found again by ID.
    fn menu_return(&mut self, menu: &Menu) {
        use Control::*;
        let target = match menu.origin {
            Origin::Row { more } => self
                .shell
                .members
                .iter()
                .position(|m| m.id == menu.id)
                .map(|i| if more { PersonMore(i) } else { Person(i) }),
            Origin::Seat => self.voice.as_ref().and_then(|v| {
                v.rooms.iter().enumerate().find_map(|(i, r)| {
                    let n = v
                        .members
                        .get(&r.id)?
                        .iter()
                        .position(|m| m.user_id == menu.id)?;
                    Some(Occupant(i, n))
                })
            }),
            Origin::Author | Origin::Tile | Origin::Event => None,
        };
        if let Some(c) = target.filter(|c| self.controls().iter().any(|(k, _)| k == c)) {
            self.focus.focused = Some(c);
        }
    }
    pub(crate) fn close_menu(&mut self, give_back: bool) {
        if let Some(menu) = self.shell.menu.take()
            && give_back
        {
            self.menu_return(&menu);
        }
    }
    fn menu_cursor(&mut self, slot: Slot) {
        if let Some(m) = &mut self.shell.menu {
            m.cursor = slot;
            if matches!(slot, Slot::Item(_)) {
                m.lit = Some(slot);
            }
        }
    }
    /// Moves the keyboard cursor to stop `k`, as a screen reader's focus does.
    pub(crate) fn menu_focus(&mut self, k: usize) -> bool {
        let Some(menu) = &self.shell.menu else {
            return false;
        };
        let Some(&slot) = self.menu_slots(&menu.id, menu.origin).get(k) else {
            return false;
        };
        self.menu_cursor(slot);
        true
    }
    /// Whether a switch under the volume is on for this person.
    pub(crate) fn menu_switch_on(&self, id: &str, slot: Slot) -> bool {
        self.voice.as_ref().is_some_and(|v| match slot {
            Slot::Gate => v.gated(id),
            Slot::Suppression => v.suppressed(id),
            _ => false,
        })
    }
    /// Flips a switch under the volume; the menu stays open, as the web's
    /// strip does while it is operated.
    fn menu_switch(&mut self, id: &str, slot: Slot) {
        if self.menu_volume(id).is_none() {
            return;
        }
        let on = !self.menu_switch_on(id, slot);
        if let Some(v) = &mut self.voice {
            match slot {
                Slot::Gate => v.set_gate(id, on),
                Slot::Suppression => v.set_suppression(id, on),
                _ => false,
            };
        }
    }
    fn set_volume(&mut self, id: &str, value: i32) {
        let value = value.clamp(0, 200) as u8;
        if let Some(v) = &mut self.voice {
            v.set_level(id, value);
        }
    }
    fn slide(&mut self, track: Rect, x: i32) {
        let Some(id) = self.shell.menu.as_ref().map(|m| m.id.clone()) else {
            return;
        };
        self.set_volume(&id, LEVELS.plain_at(track, x));
    }

    /// Input while the menu is open. False passes the event on, which closes
    /// the menu first for scrolling, focus loss, drops and a new right click.
    /// The member menu is in this window: a stage tile's goes with the
    /// stage to its own window, the others stay in the main one.
    pub(crate) fn menu_here(&self) -> bool {
        self.shell.menu.as_ref().is_some_and(|m| {
            let tile = m.origin == Origin::Tile;
            tile == self.in_popout() || tile && !self.popped()
        })
    }
    /// While the menu is open, which keeps the pointer.
    pub(crate) fn person_menu_cursor(&self) -> Option<Cursor> {
        let menu = self.shell.menu.as_ref().filter(|_| self.menu_here())?;
        let l = self.menu_layout(menu)?;
        let ((x, y), coarse) = (self.pointer?, self.shell.coarse);
        let pressed = |&(r, slot): &(Rect, Option<Slot>)| match slot {
            Some(Slot::Item(_)) => r.contains(x, y),
            Some(Slot::Gate | Slot::Suppression) => menu_switch_hit(r, coarse).contains(x, y),
            Some(Slot::Volume) | None => false,
        };
        let on = l.rows.iter().any(pressed) || l.track.is_some_and(|t| t.contains(x, y));
        Some(if on && l.rect.contains(x, y) {
            Cursor::Pointer
        } else {
            Cursor::Default
        })
    }
    pub(crate) fn menu_event(&mut self, e: &Event) -> bool {
        if !self.menu_here() {
            return false;
        }
        let Some(menu) = &self.shell.menu else {
            return false;
        };
        let (id, cursor, sliding) = (menu.id.clone(), menu.cursor, menu.sliding);
        let slots = self.menu_slots(&id, menu.origin);
        let Some(l) = self.menu_layout(menu) else {
            self.shell.menu = None;
            return false;
        };
        let under = |p: Option<(i32, i32)>| {
            let (x, y) = p?;
            l.rows
                .iter()
                .find(|(r, s)| s.is_some() && r.contains(x, y) && l.rect.contains(x, y))
                .and_then(|(_, s)| *s)
        };
        // A switch takes the press on itself, and on a touch screen a little
        // above and below it, but not on its label, as the web's.
        let coarse = self.shell.coarse;
        let switch_under = |p: Option<(i32, i32)>| {
            let (x, y) = p?;
            l.rows
                .iter()
                .find(|(r, s)| {
                    matches!(s, Some(Slot::Gate | Slot::Suppression))
                        && menu_switch_hit(*r, coarse).contains(x, y)
                        && l.rect.contains(x, y)
                })
                .and_then(|(_, s)| *s)
        };
        let step = |d: isize| {
            let n = slots.len() as isize;
            let i = slots
                .iter()
                .position(|s| *s == cursor)
                .map_or(if d > 0 { -1 } else { 0 }, |i| i as isize);
            slots[(i + d).rem_euclid(n) as usize]
        };
        match e {
            Event::Move(x, y) => {
                self.pointer = Some((*x, *y));
                if sliding && let Some(t) = l.track {
                    self.slide(t, *x);
                } else if let Some(Slot::Item(i)) = under(self.pointer) {
                    self.menu_cursor(Slot::Item(i));
                }
            }
            Event::Leave => self.pointer = None,
            Event::Down => {
                let inside = self.pointer.is_some_and(|(x, y)| l.rect.contains(x, y));
                // A press beside it closes it and still lands.
                if !inside {
                    self.close_menu(false);
                    return false;
                }
                let switch = switch_under(self.pointer);
                let hit = switch
                    .or(under(self.pointer)
                        .filter(|s| !matches!(s, Slot::Gate | Slot::Suppression)));
                let on_track = l
                    .track
                    .zip(self.pointer)
                    .is_some_and(|(t, (x, y))| t.contains(x, y));
                if let Some(m) = &mut self.shell.menu {
                    m.pressed = hit;
                    if let Some(slot) = switch {
                        m.cursor = slot;
                    }
                    if hit == Some(Slot::Volume) {
                        m.cursor = Slot::Volume;
                        m.sliding = on_track;
                    }
                }
                if on_track && let (Some(t), Some((x, _))) = (l.track, self.pointer) {
                    self.slide(t, x);
                }
            }
            Event::Up => {
                let hit = switch_under(self.pointer).or(under(self.pointer));
                let Some(m) = &mut self.shell.menu else {
                    return true;
                };
                m.sliding = false;
                match m.pressed.take().filter(|p| Some(*p) == hit) {
                    Some(Slot::Item(i)) => self.run_menu(i),
                    Some(slot @ (Slot::Gate | Slot::Suppression)) => self.menu_switch(&id, slot),
                    _ => {}
                }
            }
            Event::Key(Key::Escape | Key::Menu) => self.close_menu(true),
            Event::Key(Key::Down) => self.menu_cursor(step(1)),
            Event::Key(Key::Up) => self.menu_cursor(step(-1)),
            Event::Key(Key::Home) => self.menu_cursor(slots[0]),
            Event::Key(Key::End) => self.menu_cursor(slots[slots.len() - 1]),
            Event::Key(k @ (Key::Left | Key::Right)) if cursor == Slot::Volume => {
                let now = self.menu_volume(&id).unwrap_or(100) as i32;
                self.set_volume(&id, now + if *k == Key::Left { -5 } else { 5 });
            }
            Event::Key(Key::Enter | Key::Submit) => match cursor {
                Slot::Item(i) => self.run_menu(i),
                Slot::Gate | Slot::Suppression => self.menu_switch(&id, cursor),
                Slot::Volume => {}
            },
            Event::Text(t) if t == " " => match cursor {
                Slot::Item(i) => self.run_menu(i),
                Slot::Gate | Slot::Suppression => self.menu_switch(&id, cursor),
                Slot::Volume => {}
            },
            Event::Scroll(_) | Event::Blur | Event::Drop(_) | Event::Secondary => {
                self.close_menu(false);
                return false;
            }
            _ => {}
        }
        true
    }

    /// Runs `item` after checking it is still offered for the same person.
    fn run_menu(&mut self, item: Item) {
        let Some(menu) = self.shell.menu.take() else {
            return;
        };
        let id = menu.id.clone();
        if !self.offers(&id, menu.origin, item) {
            self.menu_return(&menu);
            if menu.origin == Origin::Event {
                return;
            }
            self.notice(tr!(
                "Profil zmienił się. Otwórz go ponownie.",
                "Profile changed. Open it again.",
                "Profil geändert. Bitte erneut öffnen."
            ));
            return;
        }
        match item {
            Item::Profile => {
                if let Some(i) = self.shell.members.iter().position(|m| m.id == id) {
                    // From a row, the card hangs off that row.
                    if matches!(menu.origin, Origin::Row { .. }) {
                        self.show_card(i)
                    } else {
                        self.show_profile(i, menu.anchor)
                    }
                } else if let Some(person) = self.known_person(&id) {
                    self.show_person(person, menu.anchor);
                }
            }
            Item::Message => self.relationship(id.clone(), SocialOp::Open(id)),
            Item::AddFriend => {
                if let Some(m) = self.shell.members.iter().find(|m| m.id == id) {
                    let op = SocialOp::Invite(m.username.clone());
                    self.quiet_relation(op);
                }
                self.menu_return(&menu);
            }
            Item::Unblock => {
                self.quiet_relation(SocialOp::Unblock(id));
                self.menu_return(&menu);
            }
            Item::CopyId => {
                self.action = Some(Action::Copy(id));
                self.menu_return(&menu);
            }
            Item::EditEvent => {
                if let Some(e) = self.meetings.get(&id).cloned() {
                    self.edit_event(&e)
                }
            }
            Item::CancelEvent => self.ask_event_cancel(id),
            Item::RemoveFriend | Item::Block | Item::KickChannel | Item::Kick | Item::Ban => {
                self.menu_return(&menu);
                self.confirm_deed(item, id, menu.origin);
            }
        }
    }
    /// Sends a friendship change without opening the conversations panel,
    /// which would also mute the microphone. The result updates the list or
    /// shows its error as a notice. The open panel takes it itself.
    pub(crate) fn quiet_relation(&mut self, op: SocialOp) {
        if self.social.open {
            return self.send_befriending(op);
        }
        self.shell.relation = Some(op.clone());
        self.action = Some(Action::Social(op));
    }

    pub(crate) fn paint_menu(&self, s: &mut Surface) {
        if !self.menu_here() {
            return;
        }
        let Some(menu) = &self.shell.menu else { return };
        let Some(l) = self.menu_layout(menu) else {
            return;
        };
        let id = (&menu.id, menu.at);
        self.paint_context_menu(s, "person menu", id, l.rect, |s| {
            self.paint_menu_rows(s, menu, &l)
        });
    }
    fn paint_menu_rows(&self, s: &mut Surface, menu: &Menu, l: &Layout) {
        let kit = self.kit(Kind::Room, PANEL);
        for (k, (row, slot)) in l.rows.iter().enumerate() {
            let state = State {
                focus: self.keyed(*slot == Some(menu.cursor)),
                ..State::default()
            };
            match slot {
                None => self.paint_context_rule(s, *row),
                Some(Slot::Volume) => {
                    let level = self.menu_volume(&menu.id).unwrap_or(100);
                    let end = row.x + row.width as i32 - 9;
                    icon(s, "speaker", row.x + 9, row.y + 8, 16, DIM);
                    label_face(
                        s,
                        row.x + 35,
                        row.y + 9,
                        end - 44,
                        web!("voice.volume"),
                        Face::new(13, 550),
                        INK,
                    );
                    let value = format!("{level}%");
                    let figures = Face::new(12, 500).tabular();
                    figures.draw(
                        s,
                        end - figures.width(&value) as i32,
                        row.y + 10,
                        &value,
                        BODY,
                    );
                    if let Some(t) = l.track {
                        let at = State {
                            hot: self.pointer.is_some_and(|(x, y)| t.contains(x, y)),
                            down: menu.sliding,
                            ..state
                        };
                        kit.range(s, t, f32::from(level) / 200., self.pointer, at);
                    }
                }
                Some(slot @ (Slot::Gate | Slot::Suppression)) => {
                    let line = Rect::new(row.x + 9, row.y + 8, row.width.saturating_sub(18), 1);
                    s.border_start(line, LINE);
                    let top = row.y + 17;
                    let (name, size, text) = if *slot == Slot::Gate {
                        ("wave", 15, web!("voice.participantGate"))
                    } else {
                        ("noiseGtcrn", 22, web!("voice.participantSuppression"))
                    };
                    icon(s, name, row.x + 9, top + (26 - size) / 2, size as u32, DIM);
                    let hit = menu_switch_hit(*row, self.shell.coarse);
                    let start = row.x + 9 + size + 10;
                    label(
                        s,
                        start,
                        LineBox::centred(13, top, 26),
                        hit.x - 12,
                        text,
                        13,
                        INK,
                    );
                    let on = self.menu_switch_on(&menu.id, *slot);
                    kit.switch(s, Rect::new(hit.x, top, 44, 26), on, state);
                }
                Some(Slot::Item(item)) => {
                    let id = ("person menu", &menu.id, menu.at, k);
                    let entry = l.place.entry(k, item.entry());
                    self.paint_context_entry(s, id, *row, &entry, *slot == menu.lit);
                }
            }
        }
    }
}
