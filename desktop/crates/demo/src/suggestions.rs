use super::*;
use stellarr_client::chat_ops::{Op, admin::BotCommand, moderation::Task};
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
    Mention,
    Command(Command),
    Person(bool),
}

use stellarr_ui::text::{Face, baseline};
use view::label_face;

fn groups() -> [(&'static str, &'static str, &'static str); 2] {
    [
        (
            "everyone",
            "wszyscy",
            tr!(
                "Wszyscy na kanale",
                "Everyone in the channel",
                "Alle im Kanal"
            ),
        ),
        (
            "here",
            "obecni",
            tr!("Osoby online", "People online", "Alle online"),
        ),
    ]
}

struct Member {
    id: String,
    username: String,
    name: String,
    key: String,
    display: String,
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
    start: usize,
    generation: u64,
    pub(super) request: Option<(usize, u64)>,
    bots: Vec<BotCommand>,
}

fn mention(draft: &Draft) -> Option<(usize, String)> {
    if draft.anchor.is_some_and(|p| p != draft.caret) {
        return None;
    }
    let before = &draft.body[..draft.caret];
    for (i, c) in before.char_indices().rev().take(33) {
        if c == '@' && (i == 0 || before[..i].ends_with(char::is_whitespace)) {
            return Some((i, before[i + 1..].to_lowercase()));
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
    fn matches(&mut self, query: &str) {
        if self.allowed("mentionEveryone") {
            for (en, pl, detail) in groups() {
                if en.starts_with(query) || pl.starts_with(query) {
                    self.choices.push(Choice {
                        pick: Pick::Mention,
                        title: format!(
                            "@{}",
                            if language::current() == language::Locale::Pl {
                                pl
                            } else {
                                en
                            }
                        ),
                        detail: detail.into(),
                    })
                }
            }
        }
        for prefix in [true, false] {
            for m in &self.members {
                if m.key.starts_with(query) == prefix && (prefix || m.display.contains(query)) {
                    self.choices.push(Choice {
                        pick: Pick::Mention,
                        title: format!("@{}", m.username),
                        detail: m.name.clone(),
                    });
                    if self.choices.len() >= 8 {
                        return;
                    }
                }
            }
        }
    }
}

impl ChatScene {
    pub fn composer_permissions(&mut self, permissions: Vec<String>) {
        self.suggestions.permissions = permissions;
        if self.suggesting() {
            self.complete_at_caret()
        }
        self.recheck_sheet();
    }
    pub fn mention_members(&mut self, members: &[stellarr_client::Member]) {
        self.suggestions.members = members
            .iter()
            .filter_map(|m| {
                let key = m.username.to_lowercase();
                if key.is_empty() || groups().iter().any(|(en, pl, _)| key == *en || key == *pl) {
                    return None;
                }
                Some(Member {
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
        if self.suggesting() {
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
        if !editing {
            return;
        }
        if let Some((start, query)) = mention(&self.room().draft) {
            self.suggestions.start = start;
            self.suggestions.matches(&query);
        }
    }
    pub(super) fn suggesting(&self) -> bool {
        !self.suggestions.choices.is_empty() && self.focus.focused == Some(Control::Input)
    }
    fn accept_choice(&mut self) {
        let p = &mut self.suggestions;
        let mut item = p.choices.swap_remove(p.selected);
        p.choices.clear();
        let start = p.start;
        if !matches!(item.pick, Pick::Mention) {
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
                Pick::Mention => unreachable!(),
            }
            self.relayout();
            return;
        }
        let draft = &mut self.rooms[self.active].draft;
        if !matches!(mention(draft),Some((i,_)) if i==start) {
            return;
        }
        if !draft.body[draft.caret..].starts_with(char::is_whitespace) {
            item.title.push(' ')
        }
        if draft.body.len() - (draft.caret - start) + item.title.len() <= 32768 {
            draft.anchor = Some(start);
            draft.insert(&item.title);
            self.relayout();
        }
    }
    pub(super) fn suggestion_rect(&self) -> (Rect, usize) {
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
        (r.contains(x, y) && y >= r.y + 6 && y < r.y + r.height as i32 - 6)
            .then(|| start + (y - r.y - 6) as usize / 36)
    }
    pub(super) fn suggestion_event(&mut self, event: &Event) -> bool {
        if !self.suggesting() {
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
    pub(super) fn paint_suggestions(&self, s: &mut Surface) {
        if !self.suggesting() || self.shell.drawer || self.overlay() || self.tools.is_open() {
            return;
        }
        let (r, start) = self.suggestion_rect();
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
            // `.mention-copy`: the name 13 px at 600 over an 11 px line; the
            // command list's `.name` is 14 px at 550 beside a 13 px summary.
            // Both stay on the line the 15 px title had.
            let ((title, high), (detail, low)) = if matches!(
                item.pick,
                Pick::Mention | Pick::Command(Command::Moderate(..))
            ) {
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
        assert_eq!(c.suggestions.choices[0].title, "@marta");
        c.event(Event::Key(Key::Down), 0);
        c.event(Event::Tab { reverse: false }, 0);
        assert_eq!(c.room().draft.body, "hej @ada dalej");
        assert_eq!(c.room().draft.caret, 8);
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
    #[test]
    fn groups_require_permission_and_aliases_do_not_impersonate_members() {
        let mut c = scene(1280);
        c.event(Event::Text("a@b".into()), 0);
        assert!(!c.suggesting());
        c.event(Event::Text(" @".into()), 0);
        assert_eq!(c.suggestions.choices.len(), 3);
        c.composer_permissions(vec!["mentionEveryone".into()]);
        assert_eq!(c.suggestions.choices.len(), 5);
        c.event(Event::Text("EV".into()), 0);
        assert_eq!(c.suggestions.choices[0].title, "@wszyscy");
        c.event(Event::Key(Key::Escape), 0);
        assert!(!c.suggesting());
        c.event(Event::Key(Key::Backspace), 0);
        c.event(Event::Key(Key::Backspace), 0);
        let (r, _) = c.suggestion_rect();
        c.event(Event::Move(r.x + 18, r.y + 54), 0);
        c.event(Event::Down, 0);
        c.event(Event::Up, 0);
        assert_eq!(c.room().draft.body, "a@b @obecni ");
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
