//! Typing is ephemeral and scoped to the visible text channel. It never
//! participates in draft persistence, send retries or message snapshots.
use super::*;
use stellarr_ui::motion::{BASE, EASE, Keyframes, Pose};
use stellarr_ui::text::LineBox;

/// `.typing.show`.
const HEIGHT: u32 = 22;
/// `blink`, a frame every 33 ms: enough for three small dots.
const BLINK: Keyframes<f32> = Keyframes::new(
    1200,
    EASE,
    1.,
    &[(0., 0.25), (0.3, 1.), (0.6, 0.25), (1., 0.25)],
)
.forever()
.every(33);
/// Each dot trails the one before by 0.2 s, from the first frame on.
const DOTS: [Keyframes<f32>; 3] = [BLINK.after(-1200), BLINK.after(-1000), BLINK.after(-800)];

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
        if self.people.is_empty() { 0 } else { HEIGHT }
    }
    pub(super) fn clear(&mut self) {
        self.people.clear();
        self.pending = None
    }
    pub(super) fn leave(&mut self, id: &str) {
        self.people.retain(|p| p.id != id)
    }
    /// Somebody writes until then. True when the line says something new.
    pub(super) fn hear(&mut self, id: String, name: String, until: u64) -> bool {
        if let Some(person) = self.people.iter_mut().find(|p| p.id == id) {
            person.until = person.until.max(until);
            let changed = person.name != name;
            person.name = name;
            return changed;
        }
        if self.people.len() >= 64 {
            return false;
        }
        self.people.push(Typist { id, name, until });
        true
    }
    /// The web's `typing.one` and `typing.many`: "Ada", "Ada i Bo" or
    /// "Ada, Bo i Cy" with the verb in number.
    pub(super) fn sentence(&self) -> Option<String> {
        let (last, others) = self.people.split_last()?;
        let last = &last.name;
        if others.is_empty() {
            return Some(tr_fmt!("{} pisze…", "{} is typing…", "{} tippt…", last));
        }
        let others: Vec<_> = others.iter().map(|p| p.name.as_str()).collect();
        let names = format!("{} {} {last}", others.join(", "), web!("common.and"));
        Some(tr_fmt!("{} piszą…", "{} are typing…", "{} tippen…", names))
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
        let first = self.typing.people.is_empty();
        let changed = self.typing.hear(id, name, until);
        if first && changed {
            self.relayout()
        }
        changed
    }
    pub fn clear_typing(&mut self) {
        self.social.writes.typing.clear();
        if !self.typing.people.is_empty() {
            self.typing.clear();
            self.relayout()
        }
    }
    pub fn remove_typist(&mut self, id: &str) {
        self.keep_typists(|p| p.id != id)
    }
    pub(super) fn expire_typing(&mut self, now: u64) {
        self.keep_typists(|p| p.until > now)
    }
    /// Those who still write, in the channel and in the conversation. The
    /// line goes with the last of them.
    fn keep_typists(&mut self, still: impl Fn(&Typist) -> bool) {
        self.social.writes.typing.people.retain(&still);
        let people = &mut self.typing.people;
        if !people.is_empty() {
            people.retain(&still);
            if people.is_empty() {
                self.relayout()
            }
        }
    }
    pub(super) fn draw_typing(&self, s: &mut Surface) {
        self.paint_typing(s, &self.typing, self.geometry.viewport);
    }
    /// The line of `typing` right under `v`.
    pub(super) fn paint_typing(&self, s: &mut Surface, typing: &Typing, v: Rect) {
        let Some(sentence) = typing.sentence() else {
            return;
        };
        let row = Rect::new(v.x, v.y + v.height as i32, v.width, HEIGHT);
        let pad = if self.geometry.w < 768 { 18 } else { 22 };
        let left = row.x + pad;
        let shown = s.ease_in("typing", (), 0., 1., BASE);
        s.group(Pose::faded(shown), row, |s| {
            for (i, blink) in DOTS.iter().enumerate() {
                let lit = s.play("typing-dot", i, blink);
                let dot = Rect::new(left + 7 * i as i32, row.y + 9, 4, 4);
                s.rounded(dot, 2, self.role_tint(6, (255. * lit).round() as u8));
            }
            view::label(
                s,
                left + 24,
                LineBox::centred(12, row.y, HEIGHT),
                row.x + row.width as i32 - pad,
                &sentence,
                12,
                DIM,
            )
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn scene() -> ChatScene {
        ChatScene::writing(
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
        c.focus.focused = Some(Control::Input);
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
    fn the_row_names_everyone_who_types() {
        let mut c = scene();
        let mut said = |id: &str, name: &str| {
            c.on_typing(0, id.into(), name.into(), 100);
            c.typing.sentence().unwrap()
        };
        assert_eq!(said("a", "Ada"), "Ada pisze…");
        assert_eq!(said("b", "Bo"), "Ada i Bo piszą…");
        assert_eq!(said("c", "Cy"), "Ada, Bo i Cy piszą…");
    }
    #[test]
    fn the_dots_ask_for_frames_only_while_someone_types() {
        let mut c = scene();
        c.steady_caret();
        let mut s = Surface::new(320, 600);
        let mut frame = |c: &mut ChatScene, now| {
            c.tick(now);
            s.frame(now, stellarr_ui::motion::Reduce::Off);
            c.draw(&mut s);
            s.next_frame()
        };
        frame(&mut c, 0);
        assert_eq!(frame(&mut c, 1000), None);
        c.on_typing(0, "a".into(), "Ada".into(), 5000);
        assert_eq!(frame(&mut c, 1100), Some(1100), "it fades in");
        frame(&mut c, 1240);
        assert_eq!(frame(&mut c, 1300), Some(1333));
        assert_eq!(frame(&mut c, 5000), None);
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
        assert_eq!(c.geometry.viewport.height, h - HEIGHT);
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
