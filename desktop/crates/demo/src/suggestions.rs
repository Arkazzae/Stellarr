use super::*;
use view::label;

const GROUPS: [(&str, &str, &str); 2] = [
    ("everyone", "wszyscy", "Wszyscy na kanale"),
    ("here", "obecni", "Osoby online"),
];

struct Member {
    username: String,
    name: String,
    key: String,
    display: String,
}

struct Choice {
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
    fn allowed(&self, key: &str) -> bool {
        self.permissions.iter().any(|k| k == key)
    }
    fn matches(&mut self, query: &str) {
        if self.allowed("mentionEveryone") {
            for (en, pl, detail) in GROUPS {
                if en.starts_with(query) || pl.starts_with(query) {
                    self.choices.push(Choice {
                        title: format!("@{pl}"),
                        detail: detail.into(),
                    })
                }
            }
        }
        for prefix in [true, false] {
            for m in &self.members {
                if m.key.starts_with(query) == prefix && (prefix || m.display.contains(query)) {
                    self.choices.push(Choice {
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
    }
    pub fn mention_members(&mut self, members: &[stellarr_client::Member]) {
        self.suggestions.members = members
            .iter()
            .filter_map(|m| {
                let key = m.username.to_lowercase();
                if key.is_empty() || GROUPS.iter().any(|(en, pl, _)| key == *en || key == *pl) {
                    return None;
                }
                Some(Member {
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
    pub(super) fn complete_at_caret(&mut self) {
        self.suggestions.choices.clear();
        self.suggestions.pressed = None;
        self.suggestions.selected = 0;
        if self.focus.focused != Some(Control::Input) || !self.preedit.is_empty() || self.no_text()
        {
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
    fn suggestion_rect(&self) -> (Rect, usize) {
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
            Event::Key(Key::Escape) => self.suggestions.choices.clear(),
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
            let split =
                (r.x + 26 + width(&item.title, 15) as i32).min(r.x + r.width as i32 * 3 / 5);
            label(
                s,
                r.x + 14,
                y + 8,
                split - 6,
                &item.title,
                15,
                if selected { LILAC } else { INK },
            );
            label(s, split, y + 10, right, &item.detail, 13, BODY);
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
            avatar_url: None,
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
        c.event(Event::Key(Key::End), 0);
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
}
