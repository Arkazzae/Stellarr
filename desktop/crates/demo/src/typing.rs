//! Typing is ephemeral and scoped to the visible text channel. It never
//! participates in draft persistence, send retries or message snapshots.
use super::*;

struct Typist {
    id: String,
    name: String,
    until: u64,
}

#[derive(Default)]
pub(super) struct Typing {
    people: Vec<Typist>,
    last: std::collections::HashMap<usize, u64>,
    pending: Option<usize>,
}
impl Typing {
    pub(super) fn deadline(&self) -> Option<u64> {
        self.people.iter().map(|p| p.until).min()
    }
    pub(super) fn height(&self) -> u32 {
        if self.people.is_empty() { 0 } else { 24 }
    }
    pub(super) fn clear(&mut self) {
        self.people.clear();
        self.pending = None
    }
    /// Who is typing, as the web's line says it: every name, the last after
    /// "and".
    pub(super) fn sentence(&self) -> Option<String> {
        let (last, others) = self.people.split_last()?;
        if others.is_empty() {
            let name = &last.name;
            return Some(tr_fmt!(
                "{name} pisze…",
                "{name} is typing…",
                "{name} schreibt…"
            ));
        }
        let others: Vec<&str> = others.iter().map(|p| p.name.as_str()).collect();
        let names = format!("{} {} {}", others.join(", "), web!("common.and"), last.name);
        Some(tr_fmt!(
            "{names} piszą…",
            "{names} are typing…",
            "{names} schreiben…"
        ))
    }
}

impl ChatScene {
    pub(super) fn typed(&mut self, now: u64) {
        if self.live.is_none()
            || self.no_text()
            || self.room().draft.body.trim_start().starts_with('/')
            || self.room().draft.body.trim().is_empty()
            // A draft with a time is not being written for now, as on the web.
            || self.room().send_at.is_some()
            || self
                .typing
                .last
                .get(&self.active)
                .is_some_and(|t| now.saturating_sub(*t) < 3000)
        {
            return;
        }
        self.typing.last.insert(self.active, now);
        self.typing.pending = Some(self.active)
    }
    pub fn take_typing(&mut self) -> Option<usize> {
        self.typing.pending.take().filter(|i| *i == self.active)
    }
    pub fn on_typing(&mut self, index: usize, id: String, name: String, until: u64) -> bool {
        if index != self.active || self.no_text() || id == self.shell.me_id {
            return false;
        }
        let people = &mut self.typing.people;
        if let Some(person) = people.iter_mut().find(|p| p.id == id) {
            person.until = person.until.max(until);
            let changed = person.name != name;
            person.name = name;
            return changed;
        }
        if people.len() >= 64 {
            return false;
        }
        people.push(Typist { id, name, until });
        if people.len() == 1 {
            self.relayout()
        }
        true
    }
    pub fn clear_typing(&mut self) {
        if !self.typing.people.is_empty() {
            self.typing.clear();
            self.relayout()
        }
    }
    pub fn remove_typist(&mut self, id: &str) {
        let people = &mut self.typing.people;
        if !people.is_empty() {
            people.retain(|p| p.id != id);
            if people.is_empty() {
                self.relayout()
            }
        }
    }
    pub(super) fn expire_typing(&mut self, now: u64) {
        let people = &mut self.typing.people;
        if !people.is_empty() {
            people.retain(|p| p.until > now);
            if people.is_empty() {
                self.relayout()
            }
        }
    }
    pub(super) fn draw_typing(&self, s: &mut Surface) {
        let p = &self.typing.people;
        if p.is_empty() {
            return;
        }
        let v = self.geometry.viewport;
        let y = v.y + v.height as i32;
        let x = self.geometry.field.x;
        let end = x + self.geometry.field.width as i32;
        let suffix = if p.len() == 1 {
            tr!("pisze…", "is typing…", "schreibt…")
        } else {
            tr!("piszą…", "are typing…", "schreiben…")
        };
        let name = if p.len() == 1 {
            p[0].name.clone()
        } else if p.len() == 2 {
            format!("{} {} {}", p[0].name, tr!("i", "and", "und"), p[1].name)
        } else {
            format!("{} +{}", p[0].name, p.len() - 1)
        };
        let right = end - width(suffix, 12) as i32 - 8;
        view::label(s, x + 6, y + 3, right, &name, 12, LILAC);
        let at = (x + 6 + width(&name, 12) as i32).min(right) + 5;
        view::label(s, at, y + 3, end, suffix, 12, BODY)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn scene() -> ChatScene {
        ChatScene::connected(
            320,
            600,
            "Noc".into(),
            "Ja".into(),
            vec!["a".into(), "b".into()],
        )
    }
    #[test]
    fn only_direct_channel_input_announces() {
        let mut c = scene();
        c.event(Event::Preedit("test".into()), 0);
        assert!(c.take_typing().is_none());
        for (now, send) in [(0, true), (2999, false), (3000, true)] {
            c.event(Event::Text("a".into()), now);
            assert_eq!(c.take_typing(), send.then_some(0));
        }
        c.focus.focused = Some(Control::Channel(1));
        c.activate(Control::Channel(1));
        c.event(Event::Text("/ban".into()), 3001);
        assert!(c.take_typing().is_none());
        c.focus.focused = Some(Control::Channel(0));
        c.activate(Control::Channel(0));
        assert_eq!(c.room().draft.body, "aaa");
        assert!(c.take_typing().is_none());
        c.open_channel_panel(0);
        c.event(Event::Text("private".into()), 7000);
        assert!(c.take_typing().is_none());
    }
    #[test]
    fn duplicate_names_refresh_by_id_and_stop_scheduling_at_expiry() {
        let mut c = scene();
        c.me_id("me".into());
        let h = c.geometry.viewport.height;
        for (room, id, until, changed) in [
            (1, "a", 100, false),
            (0, "me", 100, false),
            (0, "a", 100, true),
            (0, "b", 200, true),
            (0, "a", 300, false),
        ] {
            assert_eq!(c.on_typing(room, id.into(), "Mira".into(), until), changed)
        }
        assert_eq!(c.geometry.viewport.height, h - 24);
        assert_eq!(c.next_frame(), Some(200));
        c.tick(200);
        assert_eq!(c.next_frame(), Some(300));
        c.tick(300);
        assert!(c.next_frame().is_none());
        assert_eq!(c.geometry.viewport.height, h);
        c.on_typing(0, "a".into(), "Ala".into(), 400);
        c.focus.focused = Some(Control::Channel(1));
        c.activate(Control::Channel(1));
        assert!(c.next_frame().is_none())
    }
}
