//! What stands over a field while something is typed in it: the people a
//! name after "@" may mean, and the commands after a slash or behind the
//! plus, in the channel's composer and in an open thread's.
use super::*;
use crate::accessibility::{Snapshot, Target};
use crate::composer::chips::Place;
use accesskit::{Node, Role};
use std::sync::Arc;
use stellarr_client::chat_ops::agenda::clock::{self, Timestamp};
use stellarr_client::chat_ops::{MAX_ATTACHMENTS, Op, admin::BotCommand};
use stellarr_ui::text::{Face, baseline};
mod arguments;
mod commands;
mod matching;
pub(crate) mod people;
mod registry;
mod running;
mod sheet;
mod when;
use arguments::Active;
pub(crate) use arguments::Part;
use commands::Listing;
use people::People;
use sheet::Sheet;
pub(crate) use sheet::Stop;

fn groups() -> [(&'static str, &'static str, &'static str); 2] {
    [
        (
            "everyone",
            "wszyscy",
            web!("composer.groupMention.everyone"),
        ),
        ("here", "obecni", web!("composer.groupMention.here")),
    ]
}

struct Member {
    id: String,
    username: String,
    name: String,
    key: String,
    display: String,
    /// The username is a group's word. In the text that word calls on the
    /// group, so nobody is offered under it there.
    reserved: bool,
}

#[derive(Default)]
pub(super) struct Suggestions {
    members: Vec<Member>,
    permissions: Vec<String>,
    /// The channel's bot commands, and the request that reads them.
    generation: u64,
    pub(super) request: Option<(usize, u64)>,
    bots: Vec<Arc<BotCommand>>,
    /// The field last written in, and the name being typed in it.
    place: Option<Place>,
    name: Option<Name>,
    /// Escape put the list away for that name.
    dismissed: bool,
    people: People,
    list: Listing,
    /// The command being given its arguments in place of the draft.
    active: Option<Active>,
    /// The phone's way into the commands.
    sheet: Option<Sheet>,
}

/// What the pointer is on in the lists, the sheet or a command's box.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Spot {
    Person(usize),
    Row(usize),
    /// A command that cannot run now.
    Blocked(usize),
    Sheet(Stop),
    Command(Part),
}

/// The "@" at `start` and what of the name stands before the caret.
#[derive(PartialEq, Eq)]
struct Name {
    start: usize,
    query: String,
}

fn mention(draft: &Draft) -> Option<Name> {
    if draft.anchor.is_some_and(|p| p != draft.caret) {
        return None;
    }
    let before = &draft.body[..draft.caret];
    for (i, c) in before.char_indices().rev().take(33) {
        if c == '@' && (i == 0 || before[..i].ends_with(char::is_whitespace)) {
            return Some(Name {
                start: i,
                query: before[i + 1..].to_lowercase(),
            });
        }
        if !(c.is_alphanumeric() || matches!(c, '_' | '.' | '-')) {
            break;
        }
    }
    None
}

impl Suggestions {
    pub(super) fn allowed(&self, key: &str) -> bool {
        self.permissions.iter().any(|k| k == key)
    }
    /// Looks for the people again, keeping the place in the list. A command
    /// takes anyone but oneself.
    fn find_people(&mut self, me: &str) {
        let members = self.members.iter();
        let found = if let Some(active) = &self.active {
            let others = members.filter(|m| m.id != me);
            active
                .asked()
                .map(|query| people::matching(others, &query, false))
        } else {
            let named = members.filter(|m| !m.reserved);
            let groups = self.allowed("mentionEveryone");
            self.name
                .as_ref()
                .filter(|_| !self.dismissed)
                .map(|name| people::matching(named, &name.query, groups))
        };
        let p = &mut self.people;
        p.found = found.unwrap_or_default();
        p.selected = p.selected.min(p.found.len().saturating_sub(1));
        p.pressed = None;
    }
}

impl ChatScene {
    pub fn composer_permissions(&mut self, permissions: Vec<String>) {
        self.suggestions.permissions = permissions;
        self.suggestions.find_people(&self.shell.me_id);
        self.follow_commands();
        self.recheck_sheet();
    }
    pub fn mention_members(&mut self, members: &[stellarr_client::Member]) {
        self.suggestions.members = members
            .iter()
            .filter_map(|m| {
                let key = m.username.to_lowercase();
                if key.is_empty() {
                    return None;
                }
                Some(Member {
                    reserved: groups().iter().any(|(en, pl, _)| key == *en || key == *pl),
                    id: m.id.clone(),
                    username: m.username.clone(),
                    name: m.display_name.clone(),
                    key,
                    display: m.display_name.to_lowercase(),
                })
            })
            .collect();
        self.suggestions
            .members
            .sort_unstable_by(|a, b| a.key.cmp(&b.key));
        self.suggestions.find_people(&self.shell.me_id);
    }
    pub(super) fn receive_commands(&mut self, token: u64, bots: Vec<BotCommand>) {
        if self.suggestions.request == Some((self.active, token)) {
            self.suggestions.bots = bots.into_iter().map(Arc::new).collect();
            self.follow_commands();
        }
    }
    /// A list or the sheet is open, and takes the keys.
    pub(super) fn suggesting(&self) -> bool {
        self.command_sheet().is_some() || self.choosing() || self.naming()
    }
    /// The list of people stands over the field. The commands are what the
    /// field opened a list for, so theirs goes first.
    fn naming(&self) -> bool {
        !self.suggestions.people.found.is_empty() && !self.choosing() && self.in_place()
    }
    /// The composer on screen: the open thread's or the channel's.
    fn open_place(&self) -> Option<Place> {
        if !self.panel.reading() {
            return Some(self.active.into());
        }
        let (room, root) = self.panel.thread_place()?;
        Some(Place {
            room,
            thread: Some(root.to_owned()),
        })
    }
    /// The box of that composer, and the plus in it.
    fn field_box(&self) -> Rect {
        if self.panel.reading() {
            self.thread_box(self.panel_rect()).frame
        } else {
            self.geometry.field
        }
    }
    fn plus_rect(&self) -> Rect {
        if self.panel.reading() {
            self.thread_box(self.panel_rect()).lead
        } else {
            self.geometry.lead
        }
    }
    /// The keys are in that composer's field.
    fn field_keys(&self) -> bool {
        if self.panel.reading() {
            self.thread_field_keys()
        } else {
            self.focus.focused == Some(Control::Input)
        }
    }
    fn enter_keys(&mut self) {
        if self.panel.reading() {
            self.thread_field_focus();
        } else {
            self.focus.focused = Some(Control::Input);
        }
    }
    /// Lays the composer out again once it holds something else.
    fn refit(&mut self) {
        if self.panel.reading() {
            self.fit_thread()
        } else {
            self.relayout()
        }
    }
    /// The pointer, over the thread too.
    fn list_pointer(&self) -> Option<(i32, i32)> {
        self.pointer.or(self.panel.pointed())
    }
    /// The draft the keys write in, where a list may stand over its field:
    /// the channel's or an open thread's, while it takes plain words.
    fn listed(&self) -> Option<((usize, Option<&str>), &Draft)> {
        /// A thread nothing was written in yet has no draft.
        static NOTHING: Draft = Draft {
            body: String::new(),
            caret: 0,
            anchor: None,
        };
        if !self.preedit.is_empty() || self.no_text() {
            return None;
        }
        if !self.field_keys() {
            return None;
        }
        if self.panel.reading() {
            let (room, root) = self.panel.thread_place()?;
            let draft = self.thread_draft().unwrap_or(&NOTHING);
            return Some(((room, Some(root)), draft));
        }
        let room = self.room();
        (room.language().is_none()).then_some(((self.active, None), &room.draft))
    }
    /// Whether the keys are still in the field the list was opened for.
    fn in_place(&self) -> bool {
        self.listed().is_some_and(|((room, thread), _)| {
            let place = self.suggestions.place.as_ref();
            place.is_some_and(|p| p.room == room && p.thread.as_deref() == thread)
        })
    }
    /// Notes the field the keys are in. One just come to, with words kept
    /// from before, opens no list until something is written or moved in it.
    pub(super) fn enter_field(&mut self) {
        if self.in_place() {
            return;
        }
        let Some(((room, thread), draft)) = self.listed() else {
            return;
        };
        let place = Place {
            room,
            thread: thread.map(str::to_owned),
        };
        let (name, text) = (mention(draft), draft.body.clone());
        let p = &mut self.suggestions;
        p.place = Some(place);
        p.name = name;
        p.dismissed = true;
        p.people = People::default();
        p.list.enter(text);
    }
    /// Opens, narrows or closes the lists once the words or the caret have
    /// changed.
    pub(super) fn follow_field(&mut self) {
        self.drop_command_elsewhere();
        if self.commanding() {
            return self.follow_argument();
        }
        let name = match self.listed() {
            Some(_) if !self.in_place() => return self.enter_field(),
            Some((_, draft)) => mention(draft),
            None => None,
        };
        let p = &mut self.suggestions;
        if p.name != name {
            p.name = name;
            p.dismissed = false;
            p.people = People::default();
            p.find_people(&self.shell.me_id);
        }
        self.follow_commands();
    }
    /// Where the list of people stands: over the box it is typed in.
    fn people_card(&self) -> Rect {
        self.suggestions
            .people
            .card(self.field_box(), self.geometry.w)
    }
    /// Writes the name in place of what was typed, with a space after it,
    /// or gives the person to the command that asks for one.
    fn take_person(&mut self, i: usize, now: u64) {
        if self.commanding() {
            return self.pick_person(i);
        }
        let p = &mut self.suggestions;
        let (Some(name), Some(place)) = (&p.name, &p.place) else {
            return;
        };
        let draft = match &place.thread {
            Some(root) => self.threads.draft_mut(place.room, root),
            None => &mut self.rooms[place.room].draft,
        };
        if mention(draft).as_ref() != Some(name) {
            return;
        }
        let start = name.start;
        let mut text = format!("@{}", p.people.found[i].word);
        if !draft.body[draft.caret..].starts_with(char::is_whitespace) {
            text.push(' ')
        }
        if draft.body.len() - (draft.caret - start) + text.len() <= 32768 {
            draft.anchor = Some(start);
            draft.insert(&text);
        }
        // The caret may still stand at the name's end, before a space that
        // was there. It is written now, so the list stays away.
        p.name = mention(draft);
        p.dismissed = true;
        p.people = People::default();
        if !self.panel.reading() {
            self.typed(now);
        }
        self.refit();
    }
    /// The list's keys, its rows and the wheel over it.
    pub(super) fn people_event(&mut self, event: &Event, now: u64) -> bool {
        if !self.naming() {
            return false;
        }
        let card = self.people_card();
        let over = self.list_pointer().filter(|&(x, y)| card.contains(x, y));
        let p = &mut self.suggestions;
        match event {
            Event::Key(Key::Escape) => {
                // An empty argument opens the list by itself, so there
                // Escape leaves the command.
                if p.active.as_mut().is_some_and(|active| !active.dismiss()) {
                    return false;
                }
                p.dismissed = true;
                p.people = People::default();
            }
            Event::Tab { reverse: true } if p.active.is_some() => return false,
            Event::Key(Key::Up) => p.people.step(card, false),
            Event::Key(Key::Down) => p.people.step(card, true),
            Event::Key(Key::Enter | Key::Submit) | Event::Tab { .. } => {
                self.take_person(self.suggestions.people.selected, now)
            }
            Event::Move(x, y) if card.contains(*x, *y) && self.focus.pressed.is_none() => {
                if self.pointer.is_none_or(|(x, y)| !card.contains(x, y)) {
                    self.leave_below(now);
                }
                self.pointer = Some((*x, *y));
            }
            Event::Scroll(delta) if over.is_some() => p.people.scroll_by(card, *delta),
            Event::Down if over.is_some() => {
                p.people.pressed = over.and_then(|at| p.people.at(card, at))
            }
            Event::Up if p.people.pressed.is_some() => {
                let row = p.people.pressed.take();
                if let Some(i) = over.and_then(|at| p.people.at(card, at))
                    && row == Some(i)
                {
                    self.take_person(i, now)
                }
            }
            Event::Secondary if over.is_some() => {}
            _ => return false,
        }
        true
    }
    /// What the open list covers; the sheet covers the window.
    pub(super) fn suggestion_rect(&self) -> Rect {
        if self.command_sheet().is_some() {
            Rect::new(0, 0, self.geometry.w, self.geometry.h)
        } else if self.naming() {
            self.people_card()
        } else {
            self.list_rect()
        }
    }
    /// What a press at the pointer would reach in what is open here.
    pub(super) fn spot(&self) -> Option<Spot> {
        let at = self.list_pointer()?;
        if self.command_sheet().is_some() {
            return self.sheet_stop_at(at).map(Spot::Sheet);
        }
        if self.naming()
            && let Some(i) = self.suggestions.people.at(self.people_card(), at)
        {
            return Some(Spot::Person(i));
        }
        if self.choosing() {
            let i = self.row_at(at)?;
            return Some(if self.suggestions.list.items[i].entry.blocked.is_some() {
                Spot::Blocked(i)
            } else {
                Spot::Row(i)
            });
        }
        self.argument_part(at).map(Spot::Command)
    }
    pub(super) fn command_cursor(&self) -> Option<Cursor> {
        if self.tools.is_open() {
            return None;
        }
        Some(match self.spot() {
            None if self.command_sheet().is_some() => Cursor::Default,
            Some(Spot::Sheet(Stop::Find)) => Cursor::Text,
            Some(Spot::Command(Part::Chip(_))) => Cursor::Text,
            Some(Spot::Blocked(_)) => Cursor::Default,
            spot => spot.map(|_| Cursor::Pointer)?,
        })
    }
    /// Where the words with the keys are in the sheet or in a command.
    pub(super) fn command_ime(&self) -> Option<(i32, i32)> {
        self.sheet_ime().or_else(|| self.argument_ime())
    }
    /// The sheet, a command in the field or the list, whichever is open.
    pub(super) fn command_event(&mut self, event: &Event, now: u64) -> bool {
        if self.command_sheet().is_some() {
            return self.command_sheet_event(event);
        }
        if self.commanding() {
            return self.people_event(event, now) || self.argument_event(event, now);
        }
        self.command_list_event(event, now)
    }
    /// The people or the commands over the field as a list, as the web's:
    /// where the picked row is among the tree's items.
    pub(super) fn accessible_suggestions(&self, tree: &mut Snapshot) -> Option<usize> {
        if !self.suggesting() || self.shell.drawer || self.overlay() {
            return None;
        }
        let (p, naming) = (&self.suggestions, self.naming());
        let (name, card, selected, rows) = if naming {
            let (card, people) = (self.people_card(), &p.people);
            let rows = people.spoken(card);
            let name = web!("composer.mentionPeople");
            (name, card, Some(people.selected), rows)
        } else if self.choosing() {
            let (card, rows) = self.spoken_commands(tree);
            (web!("composer.commands.list"), card, p.list.selected, rows)
        } else {
            return None;
        };
        let mut list = Node::new(Role::ListBox);
        list.set_label(name);
        list.set_size_of_set(rows.len());
        tree.plain(Target::Read, card, list);
        let first = tree.items.len();
        for (i, (r, words)) in rows.into_iter().enumerate() {
            // A row scrolled out of the list has a name and no place.
            let r = r.unwrap_or(Rect::new(card.x, card.y, 0, 0));
            let target = Target::Suggestion(i);
            let node = tree.control(target, r, Role::ListBoxOption, words.trim_end(), false);
            node.add_action(accesskit::Action::Click);
            node.set_selected(Some(i) == selected);
            node.set_position_in_set(i);
            if !naming {
                p.list.tell(node, i)
            }
        }
        selected.map(|i| first + i)
    }
    /// A reader picked the `i`th row; the Enter that follows takes it.
    pub(super) fn focus_suggestion(&mut self, i: usize) -> bool {
        if !self.naming() {
            return self.choosing() && self.point_command(i);
        }
        let people = &mut self.suggestions.people;
        let there = i < people.found.len();
        if there {
            people.selected = i;
        }
        there
    }
    pub(super) fn paint_suggestions(&self, s: &mut Surface) {
        if self.shell.drawer || self.overlay() || self.tools.is_open() {
            return;
        }
        if self.command_sheet().is_some() {
            return self.paint_command_sheet(s);
        }
        if self.naming() {
            let (tones, card) = (&self.appearance.tones, self.people_card());
            let people = &self.suggestions.people;
            return people.paint(s, tones, card, self.list_pointer());
        }
        if self.choosing() {
            self.paint_list(s)
        } else if self.commanding() {
            self.paint_argument_hint(s)
        }
    }
}
#[cfg(test)]
mod tests;
