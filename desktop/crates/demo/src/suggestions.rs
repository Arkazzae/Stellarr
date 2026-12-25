//! What stands over a field while something is typed in it: the people and
//! the bots a name after "@" may mean, and the commands after a slash or behind the
//! plus, in the channel's composer and in an open thread's. A private
//! conversation's has the commands alone, as on the web.
use super::*;
use crate::accessibility::{Snapshot, Target};
use crate::composer::chips::Place;
use accesskit::{Node, Role};
use std::sync::Arc;
use stellarr_client::chat_ops::agenda::clock::{self, Timestamp};
use stellarr_client::chat_ops::{MAX_ATTACHMENTS, Op, admin::BotCommand};
use stellarr_ui::text::{Face, baseline};
mod arguments;
mod bot_name;
mod callable;
mod commands;
mod giving;
mod matching;
mod offer;
pub(crate) mod people;
mod registry;
mod running;
mod sheet;
mod when;
use arguments::Active;
pub(crate) use arguments::{Part, Typed};
pub(crate) use bot_name::opens_card;
use commands::Listing;
use giving::Out;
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

/// A composer the lists stand over.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Desk {
    /// A channel's, or an open thread's.
    Room(Place),
    /// The private conversation's of this id.
    Talk(String),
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
    desk: Option<Desk>,
    name: Option<Name>,
    /// Escape put the list away for that name.
    dismissed: bool,
    people: People,
    list: Listing,
    /// The command being given its arguments in place of the draft.
    active: Option<Active>,
    /// The phone's way into the commands.
    sheet: Option<Sheet>,
    /// A bot's command that the server has not taken yet.
    out: Option<Out>,
}

/// What the pointer is on in the lists, the sheet or a command's box.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Spot {
    Person(usize),
    /// One of the two words of a true-or-false argument.
    Word,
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
    /// takes anyone but oneself. The `bots` stand after the people where a
    /// message calls them: in a channel, not in its threads.
    fn find_people(&mut self, me: &str, bots: &inline::Bots) {
        let members = self.members.iter();
        let found = if let Some(active) = &self.active {
            let others = members.filter(|m| m.id != me);
            active
                .asked()
                .map(|query| people::matching(others, &query, false))
        } else {
            let named = members.filter(|m| !m.reserved);
            let groups = self.allowed("mentionEveryone");
            let desk = self.desk.as_ref();
            let calls = matches!(desk, Some(Desk::Room(place)) if place.thread.is_none());
            let name = self.name.as_ref().filter(|_| !self.dismissed);
            name.map(|name| {
                let mut found = people::matching(named, &name.query, groups);
                if calls {
                    found.extend(people::bots(bots, &self.members, &name.query));
                }
                found
            })
        };
        let p = &mut self.people;
        let before = std::mem::replace(&mut p.found, found.unwrap_or_default());
        p.selected = p.selected.min(p.found.len().saturating_sub(1));
        // A press stays with whom it is on.
        let held = p.pressed.and_then(|i| before.get(i));
        p.pressed = held.and_then(|held| {
            let same = |c: &people::Candidate| (&c.id, &c.word) == (&held.id, &held.word);
            p.found.iter().position(same)
        });
    }
}

impl ChatScene {
    /// Looks for the people again. A message for later calls no bot, so it is
    /// offered none.
    fn look_for_people(&mut self) {
        let none = inline::Bots::default();
        let later = self.channel_later_at().is_some();
        let bots = if later { &none } else { &self.callable };
        self.suggestions.find_people(&self.shell.me_id, bots);
    }
    pub fn composer_permissions(&mut self, permissions: Vec<String>) {
        self.suggestions.permissions = permissions;
        self.look_for_people();
        self.follow_commands();
        self.recheck_sheet();
    }
    pub fn mention_members(&mut self, members: &[stellarr_client::Member]) {
        let people = crate::inline::People::new(members, &self.shell.me_id);
        if self.people != people {
            self.people = people;
            self.read_words_again(None, |row| row.body.contains('@'));
        }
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
        self.look_for_people();
    }
    pub(super) fn receive_commands(&mut self, token: u64, bots: Vec<BotCommand>) {
        if self.suggestions.request == Some((self.active, token)) {
            self.suggestions.bots = bots.into_iter().map(Arc::new).collect();
            self.follow_commands();
            self.put_command_back();
        }
    }
    /// A list or the sheet is open, and takes the keys.
    pub(super) fn suggesting(&self) -> bool {
        let listing = self.choosing() || self.naming() || self.offering();
        listing || self.command_sheet().is_some()
    }
    /// The list of people stands over the field. The commands are what the
    /// field opened a list for, so theirs goes first.
    fn naming(&self) -> bool {
        !self.suggestions.people.found.is_empty() && !self.choosing() && self.in_place()
    }
    /// The composer on screen: the private conversation's, the open
    /// thread's or the channel's.
    fn open_desk(&self) -> Option<Desk> {
        if self.social.open {
            return self.talk_desk().map(|id| Desk::Talk(id.to_owned()));
        }
        if !self.panel.reading() {
            return Some(Desk::Room(self.active.into()));
        }
        let (room, root) = self.panel.thread_place()?;
        Some(Desk::Room(Place {
            room,
            thread: Some(root.to_owned()),
        }))
    }
    /// Whether `desk` is the composer on screen.
    fn on_screen(&self, desk: &Desk) -> bool {
        match desk {
            Desk::Talk(id) => self.social.open && self.talk_desk() == Some(id.as_str()),
            Desk::Room(_) if self.social.open => false,
            Desk::Room(Place { room, thread }) if self.panel.reading() => {
                let place = self.panel.thread_place();
                place.is_some_and(|(r, root)| r == *room && thread.as_deref() == Some(root))
            }
            Desk::Room(Place { room, thread }) => thread.is_none() && *room == self.active,
        }
    }
    /// The box of that composer, and the plus in it.
    fn field_box(&self) -> Rect {
        if self.social.open {
            self.talk_box().0
        } else if self.panel.reading() {
            self.thread_box(self.thread_rect()).frame
        } else {
            self.geometry.field
        }
    }
    fn plus_rect(&self) -> Rect {
        if self.social.open {
            self.talk_box().1
        } else if self.panel.reading() {
            self.thread_box(self.thread_rect()).lead
        } else {
            self.geometry.lead
        }
    }
    /// The keys are in that composer's field.
    fn field_keys(&self) -> bool {
        if self.social.open {
            self.talk_keys()
        } else if self.panel.reading() {
            self.thread_field_keys()
        } else {
            self.focus.focused == Some(Control::Input)
        }
    }
    pub(crate) fn enter_keys(&mut self) {
        if self.social.open {
            self.enter_talk();
        } else if self.panel.reading() {
            self.thread_field_focus();
        } else {
            self.focus.focused = Some(Control::Input);
        }
    }
    /// Lays the composer out again once it holds something else. A private
    /// conversation's is laid out as it is drawn.
    pub(crate) fn refit(&mut self) {
        if self.social.open {
            return;
        }
        if self.panel.reading() {
            self.fit_thread()
        } else {
            self.relayout()
        }
    }
    /// The pointer, over the thread and a private conversation too.
    pub(crate) fn list_pointer(&self) -> Option<(i32, i32)> {
        if self.social.open {
            return self.talk_pointer();
        }
        self.pointer.or(self.panel.pointed())
    }
    /// The composer's draft, whoever has the keys.
    fn desk_draft(&self) -> Option<&Draft> {
        /// A thread nothing was written in yet has no draft.
        static NOTHING: Draft = Draft::new();
        if self.social.open {
            self.talk_desk().map(|_| self.talk_draft())
        } else if self.panel.reading() {
            self.panel.thread_place()?;
            Some(self.thread_draft().unwrap_or(&NOTHING))
        } else {
            Some(&self.room().draft)
        }
    }
    fn write_desk(&mut self, mut draft: Draft) {
        // A language that was picked stays for the next code.
        if let Some(was) = self.desk_draft() {
            draft.code = was.code.again(draft.code.on);
            draft.unsaved = was.unsaved;
        }
        if self.social.open {
            self.talk_write(draft)
        } else if self.panel.reading() {
            let Some((room, root)) = self.panel.thread_place() else {
                return;
            };
            *self.threads.draft_mut(room, root) = draft;
        } else {
            self.rooms[self.active].draft = draft;
        }
        self.refit();
    }
    /// The draft the keys write in, where a list may stand over its field:
    /// while the field takes plain words.
    fn listed(&self) -> Option<&Draft> {
        if !self.preedit.is_empty() || self.wordless() || !self.field_keys() {
            return None;
        }
        self.desk_draft()
    }
    /// The composer on screen takes no plain words: there is no channel, or
    /// it holds code.
    fn wordless(&self) -> bool {
        let code = self.desk_draft().is_some_and(Draft::is_code);
        code || !self.social.open && self.no_text()
    }
    /// Whether the keys are still in the field the list was opened for.
    fn in_place(&self) -> bool {
        let desk = self.suggestions.desk.as_ref();
        self.listed().is_some() && desk.is_some_and(|desk| self.on_screen(desk))
    }
    /// The name being typed in the open field, where people are offered:
    /// not to the one person a private conversation is with.
    fn typed_name(&self) -> Option<Name> {
        self.listed()
            .filter(|_| !self.social.open)
            .and_then(mention)
    }
    /// Notes the field the keys are in. One just come to, with words kept
    /// from before, opens no list until something is written or moved in it.
    pub(super) fn enter_field(&mut self) {
        if self.in_place() {
            return;
        }
        let Some(text) = self.listed().map(|draft| draft.body.clone()) else {
            return;
        };
        let (name, desk) = (self.typed_name(), self.open_desk());
        let p = &mut self.suggestions;
        p.desk = desk;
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
        if self.listed().is_some() && !self.in_place() {
            return self.enter_field();
        }
        let name = self.typed_name();
        let p = &mut self.suggestions;
        if p.name != name {
            p.name = name;
            p.dismissed = false;
            p.people = People::default();
            self.look_for_people();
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
        let (Some(name), Some(Desk::Room(place))) = (&p.name, &p.desk) else {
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
    /// The phone's sheet is open.
    pub(crate) fn sheet_open(&self) -> bool {
        self.command_sheet().is_some()
    }
    /// What the open list covers; the sheet covers the window.
    pub(super) fn suggestion_rect(&self) -> Rect {
        if self.command_sheet().is_some() {
            Rect::new(0, 0, self.geometry.w, self.geometry.h)
        } else if self.naming() {
            self.people_card()
        } else if let Some(card) = self.offer_card() {
            card
        } else {
            self.list_rect()
        }
    }
    /// Whether an open list, the sheet or a command's hint lies over
    /// `(x, y)`, so that nothing under it answers the pointer.
    pub(crate) fn under_list(&self, x: i32, y: i32) -> bool {
        if self.suggesting() {
            let over = self.suggestion_rect().contains(x, y);
            if over || !self.offering() {
                return over;
            }
        }
        (self.argument_hint()).is_some_and(|hint| hint.rect.contains(x, y))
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
        if self.offered_at(at).is_some() {
            return Some(Spot::Word);
        }
        if self.over_command_bot() {
            return Some(Spot::Command(Part::Bot));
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
            return self.pull_argument(event)
                || self.people_event(event, now)
                || self.offer_event(event, now)
                || self.argument_event(event, now);
        }
        self.command_list_event(event, now)
    }
    /// The people or the commands over the field as a list, as the web's:
    /// where the picked row is among the tree's items.
    pub(super) fn accessible_suggestions(&self, tree: &mut Snapshot) -> Option<usize> {
        let covered = !self.social.open && (self.shell.drawer || self.overlay());
        if !self.suggesting() || covered {
            return None;
        }
        let (p, choosing) = (&self.suggestions, self.choosing());
        let (name, card, selected, rows) = if self.naming() {
            let (card, people) = (self.people_card(), &p.people);
            let rows = people.spoken(card);
            let name = web!("composer.mentionPeople");
            (name, card, Some(people.selected), rows)
        } else if choosing {
            let (card, rows) = self.spoken_commands(tree);
            (web!("composer.commands.list"), card, p.list.selected, rows)
        } else {
            self.spoken_offer()?
        };
        let mut list = Node::new(Role::ListBox);
        list.set_label(name);
        list.set_size_of_set(rows.len());
        tree.plain(Target::Read, card, list);
        let outer = tree.enter();
        let first = tree.items.len();
        for (i, (r, words)) in rows.into_iter().enumerate() {
            // A row scrolled out of the list has a name and no place.
            let r = r.unwrap_or(Rect::new(card.x, card.y, 0, 0));
            let target = Target::Suggestion(i);
            let node = tree.control(target, r, Role::ListBoxOption, words.trim_end(), false);
            node.add_action(accesskit::Action::Click);
            node.set_selected(Some(i) == selected);
            node.set_position_in_set(i);
            if choosing {
                p.list.tell(node, i)
            }
        }
        tree.leave(outer);
        if choosing {
            self.accessible_command_bot(tree, false)
        }
        selected.map(|i| first + i)
    }
    /// A reader picked the `i`th row; the Enter that follows takes it.
    pub(super) fn focus_suggestion(&mut self, i: usize) -> bool {
        if !self.naming() {
            return self.light_offer(i) || self.choosing() && self.point_command(i);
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
        self.paint_commands(s)
    }
    /// The list of commands, or what the argument with the keys is for.
    pub(crate) fn paint_commands(&self, s: &mut Surface) {
        if self.choosing() {
            self.paint_list(s)
        } else if self.commanding() {
            self.paint_argument_hint(s);
            self.paint_offer(s)
        }
    }
}
#[cfg(test)]
mod tests;
