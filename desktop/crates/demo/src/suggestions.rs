use super::*;
use crate::composer::chips::Place;
use stellarr_client::chat_ops::{Op, admin::BotCommand, moderation::Task};
pub(crate) mod people;
use people::People;
pub(super) enum Command {
    File,
    Poll,
    Schedule,
    Event,
    Pinned,
    Status,
    Bot(BotCommand),
    Moderate(Task, String),
}
enum Pick {
    Spoiler,
    Code,
    Command(Command),
    Person(bool),
}

use crate::accessibility::{Snapshot, Target};
use accesskit::{Node, Role};
use stellarr_ui::text::{Face, baseline};
use view::label_face;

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

struct Choice {
    pick: Pick,
    title: String,
    detail: String,
}

#[derive(Default)]
pub(super) struct Suggestions {
    members: Vec<Member>,
    permissions: Vec<String>,
    choices: Vec<Choice>,
    selected: usize,
    pressed: Option<usize>,
    generation: u64,
    pub(super) request: Option<(usize, u64)>,
    bots: Vec<BotCommand>,
    /// The field last written in, and the name being typed in it.
    place: Option<Place>,
    name: Option<Name>,
    /// Escape put the list away for that name.
    dismissed: bool,
    people: People,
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
    fn commands(&mut self, query: &str, me: &str) {
        use Command::*;
        let query = query.to_lowercase();
        let (word, person) = query.split_once(' ').unwrap_or((&query, ""));
        let ban = matches!(word, "ban" | "zbanuj" | "sperren");
        if query.contains(' ') {
            if !((ban && self.allowed("manageBans"))
                || (matches!(word, "kick" | "wyrzuć" | "entfernen")
                    && self.allowed("moderateMembers")))
            {
                return;
            }
            let input = person.trim_start_matches('@');
            for m in self
                .members
                .iter()
                .filter(|m| m.id != me && (m.key.starts_with(input) || m.display.contains(input)))
                .take(8)
            {
                let (task, verb) = if ban {
                    (Task::Ban(m.id.clone(), String::new()), web!("common.block"))
                } else {
                    (
                        Task::Kick(m.id.clone()),
                        tr!("Usuń z serwera", "Kick from server", "Vom Server entfernen"),
                    )
                };
                self.choices.push(Choice {
                    title: format!("@{}", m.username),
                    detail: m.name.clone(),
                    pick: Pick::Command(Moderate(task, format!("{verb} · @{}", m.username))),
                });
            }
            return;
        }
        let mut add = |local: &str, en: &str, detail: &str, pick: Pick| {
            if local.starts_with(word) || en.starts_with(word) {
                self.choices.push(Choice {
                    title: format!("/{local}"),
                    detail: detail.into(),
                    pick,
                });
            }
        };
        let allowed = |key: &str| self.permissions.iter().any(|k| k == key);
        if allowed("attachFiles") {
            add(
                web!("composer.command.file.name"),
                "file",
                tr!("Wybierz załączniki", "Choose attachments", "Anhänge wählen"),
                Pick::Command(File),
            );
        }
        add(
            web!("composer.command.poll.name"),
            "poll",
            tr!("Utwórz ankietę", "Create a poll", "Umfrage erstellen"),
            Pick::Command(Poll),
        );
        if allowed("createEvents") {
            add(
                web!("composer.command.event.name"),
                "event",
                web!("composer.event.title"),
                Pick::Command(Event),
            );
        }
        add(
            web!("composer.command.schedule.name"),
            "schedule",
            web!("composer.schedule.menu"),
            Pick::Command(Schedule),
        );
        add(
            "spoiler",
            "spoiler",
            tr!(
                "Ukryj fragment wiadomości",
                "Hide part of a message",
                "Nachricht teilweise verbergen"
            ),
            Pick::Spoiler,
        );
        add(
            web!("composer.command.code.name"),
            "code",
            tr!(
                "Włącz edytor kodu",
                "Open code editor",
                "Code-Editor öffnen"
            ),
            Pick::Code,
        );
        add(
            web!("composer.command.pinned.name"),
            "pinned",
            tr!(
                "Przypięte wiadomości",
                "Pinned messages",
                "Angeheftete Nachrichten"
            ),
            Pick::Command(Pinned),
        );
        add(
            "status",
            "status",
            tr!(
                "Zmień status profilu",
                "Change profile status",
                "Profilstatus ändern"
            ),
            Pick::Command(Status),
        );
        if allowed("moderateMembers") {
            add(
                web!("composer.command.kick.name"),
                "kick",
                tr!(
                    "Usuń osobę z serwera",
                    "Kick a member",
                    "Mitglied entfernen"
                ),
                Pick::Person(false),
            );
        }
        if allowed("manageBans") {
            add(
                web!("composer.command.ban.name"),
                "ban",
                tr!("Zablokuj osobę", "Ban a member", "Mitglied sperren"),
                Pick::Person(true),
            );
        }
        for cmd in &self.bots {
            if cmd.name.to_lowercase().starts_with(word) {
                self.choices.push(Choice {
                    title: format!("/{}", cmd.name),
                    detail: format!("{} · {}", cmd.bot.name, cmd.description),
                    pick: Pick::Command(Bot(cmd.clone())),
                });
            }
        }
    }
    /// Looks for the people again, keeping the place in the list.
    fn find_people(&mut self) {
        let groups = self.allowed("mentionEveryone");
        let p = &mut self.people;
        p.found = match &self.name {
            Some(name) if !self.dismissed => people::matching(&self.members, &name.query, groups),
            _ => Vec::new(),
        };
        p.selected = p.selected.min(p.found.len().saturating_sub(1));
        p.pressed = None;
    }
}

impl ChatScene {
    pub fn composer_permissions(&mut self, permissions: Vec<String>) {
        self.suggestions.permissions = permissions;
        self.suggestions.find_people();
        if !self.suggestions.choices.is_empty() {
            self.complete_at_caret()
        }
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
        self.suggestions.find_people();
        if !self.suggestions.choices.is_empty() {
            self.complete_at_caret()
        }
    }
    pub(super) fn receive_commands(&mut self, token: u64, bots: Vec<BotCommand>) {
        if self.suggestions.request == Some((self.active, token)) {
            self.suggestions.bots = bots;
            let selected = self.suggestions.selected;
            self.complete_at_caret();
            self.suggestions.selected =
                selected.min(self.suggestions.choices.len().saturating_sub(1));
        }
    }
    fn slash(&self) -> Option<&str> {
        let d = &self.room().draft;
        if self.live.is_none()
            || self.room().mode.is_some()
            || d.anchor.is_some()
            || d.caret != d.body.len()
            || d.body.len() > 128
            || d.body.contains('\n')
        {
            return None;
        }
        d.body.strip_prefix('/')
    }
    pub(super) fn complete_at_caret(&mut self) {
        self.suggestions.choices.clear();
        self.suggestions.pressed = None;
        self.suggestions.selected = 0;
        let editing = self.focus.focused == Some(Control::Input)
            && self.preedit.is_empty()
            && !self.no_text()
            && self.room().language().is_none();
        if editing && let Some(query) = self.slash().map(str::to_owned) {
            let p = &mut self.suggestions;
            if p.request.is_none_or(|(i, _)| i != self.active) && self.action.is_none() {
                p.generation = p.generation.wrapping_add(1);
                p.request = Some((self.active, p.generation));
                p.bots.clear();
                self.action = Some(Action::Chat(self.active, Op::SuggestCommands(p.generation)));
            }
            p.commands(&query, &self.shell.me_id);
            return;
        }
        self.suggestions.request = None;
        self.suggestions.bots.clear();
    }
    pub(super) fn suggesting(&self) -> bool {
        self.choosing() || self.naming()
    }
    /// The command list stands over the field.
    fn choosing(&self) -> bool {
        !self.suggestions.choices.is_empty() && self.focus.focused == Some(Control::Input)
    }
    /// The list of people stands over the field. The commands are what the
    /// field opened a list for, so theirs goes first.
    fn naming(&self) -> bool {
        !self.suggestions.people.found.is_empty() && !self.choosing() && self.in_place()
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
        if self.panel.reading() {
            let (room, root) = self.panel.thread_place()?;
            let draft = self.thread_draft().unwrap_or(&NOTHING);
            return self
                .thread_field_keys()
                .then_some(((room, Some(root)), draft));
        }
        (self.focus.focused == Some(Control::Input) && self.room().language().is_none())
            .then(|| ((self.active, None), &self.room().draft))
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
        let name = mention(draft);
        let p = &mut self.suggestions;
        p.place = Some(place);
        p.name = name;
        p.dismissed = true;
        p.people = People::default();
    }
    /// Opens, narrows or closes the list of people once the words or the
    /// caret have changed.
    pub(super) fn follow_field(&mut self) {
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
            p.find_people();
        }
    }
    /// Where the list of people stands: over the box it is typed in.
    fn people_card(&self) -> Rect {
        let over = if self.panel.reading() {
            self.thread_box(self.panel_rect()).frame
        } else {
            self.geometry.field
        };
        self.suggestions.people.card(over, self.geometry.w)
    }
    /// Writes the name in place of what was typed, with a space after it.
    fn take_person(&mut self, i: usize, now: u64) {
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
        if self.panel.reading() {
            self.fit_thread();
        } else {
            self.typed(now);
            self.relayout();
        }
    }
    /// The list's keys, its rows and the wheel over it.
    pub(super) fn people_event(&mut self, event: &Event, now: u64) -> bool {
        if !self.naming() {
            return false;
        }
        let card = self.people_card();
        let pointer = self.pointer.or(self.panel.pointed());
        let over = pointer.filter(|&(x, y)| card.contains(x, y));
        let p = &mut self.suggestions;
        match event {
            Event::Key(Key::Escape) => {
                p.dismissed = true;
                p.people = People::default();
            }
            Event::Key(Key::Up) => p.people.step(card, false),
            Event::Key(Key::Down) => p.people.step(card, true),
            Event::Key(Key::Enter | Key::Submit) | Event::Tab { .. } => {
                self.take_person(self.suggestions.people.selected, now)
            }
            Event::Move(x, y) if card.contains(*x, *y) && self.focus.pressed.is_none() => {
                if self.pointer.is_none_or(|(x, y)| !card.contains(x, y)) {
                    // What lies under the list lets go of the pointer.
                    self.channel_panel_event(&Event::Leave, now);
                    self.focus.hovered = None;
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
    fn accept_choice(&mut self) {
        let p = &mut self.suggestions;
        let item = p.choices.swap_remove(p.selected);
        p.choices.clear();
        p.request = None;
        p.bots.clear();
        if self.slash().is_none() {
            return;
        }
        self.rooms[self.active].draft = Draft::default();
        match item.pick {
            Pick::Spoiler => self.insert_spoiler(),
            Pick::Code => self.toggle_code(),
            Pick::Command(command) => self.slash_form(command),
            Pick::Person(ban) => {
                self.editor_mut().insert(if ban {
                    tr!("/zbanuj @", "/ban @", "/sperren @")
                } else {
                    tr!("/wyrzuć @", "/kick @", "/entfernen @")
                });
                self.complete_at_caret()
            }
        }
        self.relayout();
    }
    pub(super) fn suggestion_rect(&self) -> (Rect, usize) {
        if self.naming() {
            return (self.people_card(), 0);
        }
        let f = self.geometry.field;
        let p = &self.suggestions;
        let count = p.choices.len().min(((f.y - 22) / 36).max(1) as usize);
        let start = p.selected / count * count;
        let h = count.min(p.choices.len() - start) as u32 * 36 + 12;
        (
            Rect::new(f.x, f.y - h as i32 - 6, f.width.min(464), h),
            start,
        )
    }
    pub(super) fn choice_at(&self, x: i32, y: i32) -> Option<usize> {
        if !self.suggesting() {
            return None;
        }
        let (r, start) = self.suggestion_rect();
        if self.naming() {
            return self.suggestions.people.at(r, (x, y));
        }
        (r.contains(x, y) && y >= r.y + 6 && y < r.y + r.height as i32 - 6)
            .then(|| start + (y - r.y - 6) as usize / 36)
    }
    pub(super) fn suggestion_event(&mut self, event: &Event) -> bool {
        if !self.choosing() {
            return false;
        }
        let n = self.suggestions.choices.len();
        match event {
            Event::Key(Key::Escape) => {
                self.suggestions.request = None;
                self.suggestions.choices.clear()
            }
            Event::Key(Key::Up) => {
                self.suggestions.selected = (self.suggestions.selected + n - 1) % n
            }
            Event::Key(Key::Down) => {
                self.suggestions.selected = (self.suggestions.selected + 1) % n
            }
            Event::Key(Key::Enter) | Event::Tab { .. } => self.accept_choice(),
            Event::Move(x, y)
                if self.choice_at(*x, *y).is_some() && self.focus.pressed.is_none() =>
            {
                self.pointer = Some((*x, *y));
                self.focus.hovered = None;
                self.suggestions.selected = self.choice_at(*x, *y).unwrap();
            }
            Event::Down => {
                self.suggestions.pressed = self.pointer.and_then(|(x, y)| self.choice_at(x, y));
                if let Some(i) = self.suggestions.pressed {
                    self.suggestions.selected = i;
                } else {
                    self.suggestions.choices.clear();
                    return false;
                }
            }
            Event::Up if self.suggestions.pressed.is_some() => {
                if self.suggestions.pressed.take()
                    == self.pointer.and_then(|(x, y)| self.choice_at(x, y))
                {
                    self.accept_choice()
                }
            }
            _ => return false,
        }
        true
    }
    /// The people or the commands over the field as a list, as the web's:
    /// where the picked row is among the tree's items.
    pub(super) fn accessible_suggestions(&self, tree: &mut Snapshot) -> Option<usize> {
        if !self.suggesting() || self.shell.drawer || self.overlay() {
            return None;
        }
        let (card, start) = self.suggestion_rect();
        let p = &self.suggestions;
        let (name, selected, rows) = if self.naming() {
            let rows = p.people.spoken(card);
            (web!("composer.mentionPeople"), p.people.selected, rows)
        } else {
            let row = |(i, item): (usize, &Choice)| {
                let y = card.y + 6 + 36 * (i as i32 - start as i32);
                let r = Rect::new(card.x + 6, y, card.width.saturating_sub(12), 36);
                let words = format!("{} {}", item.title, item.detail);
                (r.intersection(card), words)
            };
            let rows = p.choices.iter().enumerate().map(row).collect();
            (web!("composer.commands.list"), p.selected, rows)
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
            node.set_selected(i == selected);
            node.set_position_in_set(i);
        }
        Some(first + selected)
    }
    /// A reader picked the `i`th row; the Enter that follows takes it.
    pub(super) fn focus_suggestion(&mut self, i: usize) -> bool {
        let (naming, choosing) = (self.naming(), self.choosing());
        let p = &mut self.suggestions;
        if naming && i < p.people.found.len() {
            p.people.selected = i;
        } else if choosing && i < p.choices.len() {
            p.selected = i;
        } else {
            return false;
        }
        true
    }
    pub(super) fn paint_suggestions(&self, s: &mut Surface) {
        if !self.suggesting() || self.shell.drawer || self.overlay() || self.tools.is_open() {
            return;
        }
        let (r, start) = self.suggestion_rect();
        if self.naming() {
            let pointer = self.pointer.or(self.panel.pointed());
            return self
                .suggestions
                .people
                .paint(s, &self.appearance.tones, r, pointer);
        }
        s.rounded(r, 12, PANEL);
        s.border(r, 12, 1, LINE);
        let right = r.x + r.width as i32 - 14;
        for (i, item) in self
            .suggestions
            .choices
            .iter()
            .enumerate()
            .skip(start)
            .take(((r.height - 12) / 36) as usize)
        {
            let y = r.y + 6 + 36 * (i - start) as i32;
            let selected = i == self.suggestions.selected;
            if selected {
                s.rounded(
                    Rect::new(r.x + 6, y, r.width.saturating_sub(12), 36),
                    8,
                    SOFT,
                )
            }
            // The command list's `.name` is 14 px at 550 beside a 13 px
            // summary. Both stay on the line the 15 px title had.
            let ((title, high), (detail, low)) =
                if matches!(item.pick, Pick::Command(Command::Moderate(..))) {
                    ((Face::new(13, 600), 13), (Face::regular(11), 11))
                } else {
                    ((Face::new(14, 550), 14), (Face::regular(13), 13))
                };
            let line = y + 8 + baseline(15);
            let split =
                (r.x + 26 + title.width(&item.title) as i32).min(r.x + r.width as i32 * 3 / 5);
            label_face(
                s,
                r.x + 14,
                line - baseline(high),
                split - 6,
                &item.title,
                title,
                if selected { LILAC } else { INK },
            );
            label_face(
                s,
                split,
                line - baseline(low),
                right,
                &item.detail,
                detail,
                BODY,
            );
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::accessibility::Item;
    fn scene(w: u32) -> ChatScene {
        let mut scene =
            ChatScene::connected(w, 620, "Serwer".into(), "Ja".into(), vec!["ogólny".into()]);
        let users = [
            "everyone", "here", "wszyscy", "obecni", "marta", "ada", "żaba",
        ]
        .map(|name| stellarr_client::Member {
            id: name.into(),
            username: name.into(),
            display_name: if name == "ada" {
                "Marta A.".into()
            } else {
                name.into()
            },
            presence: "online".into(),
            ..Default::default()
        });
        scene.mention_members(&users);
        scene
    }
    #[test]
    fn matches_at_caret_without_overwriting_suffix_or_sending() {
        let mut c = scene(320);
        c.event(Event::Text("hej @MA dalej".into()), 0);
        for _ in 0..6 {
            c.event(Event::Key(Key::Left), 0);
        }
        assert_eq!(c.suggestions.people.found[0].word, "marta");
        c.event(Event::Key(Key::Down), 0);
        c.event(Event::Tab { reverse: false }, 0);
        assert_eq!(c.room().draft.body, "hej @ada dalej");
        assert_eq!(c.room().draft.caret, 8);
        // The caret stands at the end of a name again, and it is written.
        assert!(!c.suggesting());
        assert!(c.action.is_none());
        // The narrow editor wraps the suffix. End stops at a visual line break.
        for _ in 0..6 {
            c.event(Event::Key(Key::Right), 0);
        }
        assert_eq!(c.room().draft.caret, c.room().draft.body.len());
        c.event(Event::Text(" @Ż".into()), 0);
        c.event(Event::Key(Key::Enter), 0);
        assert_eq!(c.room().draft.body, "hej @ada dalej @żaba ");
        assert!(c.action.is_none());
    }
    /// The field stays where it was with what is typed, and the list over
    /// it reads as the web's, led to from the field.
    #[test]
    fn a_reader_keeps_the_field_and_hears_the_picked_row() {
        let mut c = scene(1280);
        c.event(Event::Text("hej @ma".into()), 0);
        let row = |c: &ChatScene| {
            let tree = Snapshot::new(1., None, Some(c));
            let field = tree.items.iter().find(|i| i.focused).unwrap();
            assert_eq!(field.node.value(), Some("hej @ma"));
            let row = &tree.items[field.leads.unwrap()].node;
            assert_eq!(row.is_selected(), Some(true));
            row.label().unwrap().to_owned()
        };
        assert_eq!(row(&c), "marta @marta");
        c.event(Event::Key(Key::Down), 0);
        assert_eq!(row(&c), "Marta A. @ada");
        // A click from the reader moves to a row, and its Enter takes it.
        let tree = Snapshot::new(1., None, Some(&c));
        let named = |i: &&Item| i.node.label() == Some("marta @marta");
        let marta = tree.items.iter().find(named).unwrap();
        assert!(marta.focus(None, Some(&mut c)));
        c.event(Event::Key(Key::Enter), 0);
        assert_eq!(c.room().draft.body, "hej @marta ");
    }
    #[test]
    fn groups_require_permission_and_aliases_do_not_impersonate_members() {
        let mut c = scene(1280);
        c.event(Event::Text("a@b".into()), 0);
        assert!(!c.suggesting());
        c.event(Event::Text(" @".into()), 0);
        assert_eq!(c.suggestions.people.found.len(), 3);
        c.composer_permissions(vec!["mentionEveryone".into()]);
        assert_eq!(c.suggestions.people.found.len(), 5);
        c.event(Event::Text("EV".into()), 0);
        assert_eq!(c.suggestions.people.found[0].word, "wszyscy");
        c.event(Event::Key(Key::Escape), 0);
        assert!(!c.suggesting());
        // Put away for this word, whoever comes meanwhile.
        c.composer_permissions(vec!["mentionEveryone".into()]);
        assert!(!c.suggesting());
        c.event(Event::Key(Key::Backspace), 0);
        c.event(Event::Key(Key::Backspace), 0);
        let (r, _) = c.suggestion_rect();
        c.event(Event::Move(r.x + 18, r.y + 54), 0);
        c.event(Event::Down, 0);
        c.event(Event::Up, 0);
        assert_eq!(c.room().draft.body, "a@b @obecni ");
    }

    fn crowd(c: &mut ChatScene) {
        let users: Vec<_> = (0..12)
            .map(|i| stellarr_client::Member {
                id: format!("id{i}"),
                username: format!("osoba{i:02}"),
                display_name: format!("Osoba {i}"),
                ..Default::default()
            })
            .collect();
        c.mention_members(&users);
    }
    #[test]
    fn a_long_list_scrolls_and_the_pointer_chooses_nothing_by_itself() {
        let mut c = scene(1280);
        crowd(&mut c);
        c.event(Event::Text("@".into()), 0);
        let (card, _) = c.suggestion_rect();
        let field = c.geometry.field;
        assert_eq!((card.x, card.width, card.height), (field.x + 1, 390, 300));
        assert_eq!(card.y + 300, field.y - 7);
        // The pointer only marks a row: Enter still takes the first one.
        let (x, y) = (card.x + 30, card.y + 150);
        c.event(Event::Move(x, y), 0);
        assert_eq!(c.choice_at(x, y), Some(3));
        assert_eq!(c.suggestions.people.selected, 0);
        let transcript = c.room().timeline.offset();
        c.event(Event::Scroll(44), 0);
        assert_eq!(c.choice_at(x, y), Some(4));
        assert_eq!(c.room().timeline.offset(), transcript);
        // The keys bring their row into sight, round the end too.
        c.event(Event::Key(Key::Up), 0);
        assert_eq!(c.suggestions.people.selected, 7);
        assert_eq!(c.choice_at(x, card.y + card.height as i32 - 12), Some(7));
        c.event(Event::Key(Key::Down), 0);
        assert_eq!(c.choice_at(x, card.y + 12), Some(0));
        c.event(Event::Key(Key::Enter), 0);
        assert_eq!(c.room().draft.body, "@osoba00 ");
    }
    #[test]
    fn a_low_window_keeps_the_whole_list_in_reach() {
        let mut c = scene(1280);
        c.resize(1280, 300);
        crowd(&mut c);
        c.event(Event::Text("@".into()), 0);
        let (card, _) = c.suggestion_rect();
        assert!(card.y >= 0 && card.y + (card.height as i32) < c.geometry.field.y);
        c.event(Event::Key(Key::Up), 0);
        let (x, low) = (card.x + 30, card.y + card.height as i32 - 12);
        assert_eq!(c.choice_at(x, low), Some(7));
    }
    #[test]
    fn words_kept_from_before_open_no_list_by_themselves() {
        let mut c = scene(1280);
        c.rooms[0].draft = Draft::kept("hej @ma");
        c.event(Event::Move(5, 5), 0);
        assert!(!c.suggesting());
        c.event(Event::Text("r".into()), 0);
        assert!(c.suggesting());
    }

    #[test]
    fn slash_moderation_is_permission_gated_and_requires_confirmation() {
        let mut c = scene(320);
        c.event(Event::Text("/ban".into()), 0);
        assert!(matches!(
            c.take_action(),
            Some(Action::Chat(0, Op::SuggestCommands(_)))
        ));
        assert!(!c.suggesting());
        c.composer_permissions(vec!["manageBans".into()]);
        c.event(Event::Key(Key::Backspace), 0);
        c.event(Event::Key(Key::Enter), 0);
        assert_eq!(c.room().draft.body, "/zbanuj @");
        c.take_action();
        c.event(Event::Text("ż".into()), 0);
        c.event(Event::Key(Key::Enter), 0);
        assert!(c.tools.is_open());
        assert!(c.take_action().is_none());
    }
    #[test]
    fn slash_kick_and_ban_close_once_done() {
        use stellarr_client::chat_ops::{ResultView, moderation::View};
        for (permission, typed, task) in [
            ("moderateMembers", "/kick @ż", Task::Kick("żaba".into())),
            (
                "manageBans",
                "/ban @ż",
                Task::Ban("żaba".into(), String::new()),
            ),
        ] {
            let mut c = scene(1280);
            c.composer_permissions(vec![permission.into()]);
            c.event(Event::Text(typed.into()), 0);
            c.take_action();
            c.event(Event::Key(Key::Enter), 0);
            assert!(c.tools.is_open(), "{typed}: asks first");
            c.event(Event::Key(Key::Down), 0);
            c.event(Event::Key(Key::Enter), 0);
            assert_eq!(c.take_action(), Some(Action::Chat(0, Op::Moderate(task))));
            // As on the web, the card closes and nothing opens after it.
            c.chat_result(0, ResultView::Moderated(View::Done));
            assert!(!c.tools.is_open(), "{typed}: closed");
            assert!(c.take_action().is_none(), "{typed}: nothing sent");
        }
    }
    #[test]
    fn slash_bot_lookup_is_scoped_and_never_automatically_invokes() {
        use stellarr_client::chat_ops::admin::{Bot, Field};
        let mut c = scene(1280);
        c.event(Event::Text("/weather".into()), 0);
        let Some(Action::Chat(0, Op::SuggestCommands(token))) = c.take_action() else {
            panic!()
        };
        let bot = BotCommand {
            installation_id: "botid".into(),
            name: "weather".into(),
            description: "Weather".into(),
            bot: Bot {
                name: "Weather bot".into(),
            },
            options: vec![Field {
                name: "City".into(),
                kind: "string".into(),
                required: true,
                description: "Where?".into(),
            }],
        };
        c.receive_commands(token + 1, vec![bot.clone()]);
        assert!(!c.suggesting());
        c.receive_commands(token, vec![bot]);
        c.event(Event::Tab { reverse: false }, 0);
        assert!(c.tools.is_open());
        assert!(c.take_action().is_none());
        assert!(c.room().draft.body.is_empty());
    }
}
