use super::*;
mod pads;
use crate::appearance::{modifier_alone, refusal};
pub(crate) use pads::{Part, Soundboard};
use stellarr_client::voice::{
    board::{Board, Request as R, Sound, View},
    keys::{Bindings, Chord, labels},
};

/// The voice shortcuts being set.
#[derive(Default)]
pub(super) struct State {
    pending: Option<usize>,
    draft: Option<Bindings>,
}

#[derive(Clone)]
pub(super) enum Step {
    Keys(Bindings),
    Record(usize),
}

fn choice(label: impl Into<String>, step: Step) -> Choice {
    (label.into(), Pick::Board(Box::new(step)))
}
fn request(label: impl Into<String>, r: R) -> Choice {
    run(label, Op::Board(Box::new(r)))
}

impl ChatScene {
    /// The sheet that sets the voice shortcuts.
    pub(crate) fn open_bindings(&mut self) {
        let Some(v) = self.voice.as_mut() else { return };
        v.stop_talking();
        let keys = v.keys.clone();
        self.leave_full_screen();
        self.tools.bindings(keys)
    }
    /// An answer nobody else was waiting for: the settings and the server's
    /// settings take their own.
    pub(super) fn board_view(&mut self, view: View) {
        match view {
            View::Board(board) => self.take_sounds(Ok(board)),
            View::Keys(keys) => {
                let Some(v) = self.voice.as_mut() else { return };
                v.stop_talking();
                v.keys = keys.clone();
                self.tools.bindings(keys);
                self.tools.hint = tr!(
                    "Zapisano na koncie.",
                    "Saved to account.",
                    "Im Konto gespeichert."
                )
                .into()
            }
            View::Audible(on) => {
                if let Some(v) = self.voice.as_mut() {
                    v.set_board_arrivals(on)
                }
            }
            _ => {}
        }
    }
    pub(super) fn board_pick(&mut self, step: Step) {
        let t = &mut self.tools;
        match step {
            Step::Keys(keys) => t.bindings(keys),
            Step::Record(i) => {
                t.board.pending = Some(i);
                t.error.clear();
                t.hint = tr!(
                    "Skrót · Esc wróć · ⌫ usuń",
                    "Shortcut · Esc back · ⌫ clear",
                    "Taste · Esc zurück · ⌫ löschen"
                )
                .into();
            }
        }
    }
    /// Typing goes to the shortcut being recorded, not the field below.
    pub(super) fn board_event(&mut self, e: &Event) -> bool {
        if self.tools.board.pending.is_some() && matches!(e, Event::Text(_) | Event::Preedit(_)) {
            return true;
        }
        if matches!(e, Event::Blur) {
            self.tools.board.pending = None
        }
        false
    }
    pub fn block_talk(&self) -> bool {
        self.shell.card.is_some() || self.tools.is_open() || self.social.private_fields()
    }
    pub fn record_key(&mut self, c: &Chord) -> bool {
        if self.record_talk_key(c) {
            return true;
        }
        let t = &mut self.tools;
        let Some(i) = t.board.pending else {
            return false;
        };
        // Modifiers alone do not make a chord; the main key is still to come.
        if modifier_alone(c) {
            return true;
        }
        if let Some(mut keys) = t.board.draft.clone() {
            let clear = matches!(c.code.as_str(), "Backspace" | "Delete");
            if c.code == "Escape" {
                t.bindings(keys)
            } else if let Err(e) = keys.assign(i, (!clear).then(|| c.clone())) {
                // As on the web, a refused chord leaves the recording open.
                t.error = refusal(e).into_owned()
            } else {
                t.bindings(keys);
                t.selected = i;
            }
        }
        true
    }
}
impl Tools {
    fn bindings(&mut self, b: Bindings) {
        let mut items = labels()
            .iter()
            .enumerate()
            .map(|(i, name)| choice(format!("{name}  ·  {}", b.label(i)), Step::Record(i)))
            .collect::<Vec<_>>();
        items.push(request(
            tr!(
                "Zapisz skróty na koncie",
                "Save shortcuts to account",
                "Tasten im Konto speichern"
            ),
            R::Bindings(b.clone()),
        ));
        items.push(choice(
            web!("keybinds.reset"),
            Step::Keys(Bindings::default()),
        ));
        self.show(
            tr!("Skróty głosowe", "Voice shortcuts", "Sprachtasten"),
            tr!(
                "Wybierz, przypisz i zapisz.",
                "Choose, assign and save.",
                "Auswählen, zuweisen und speichern."
            ),
            items,
        );
        self.board.draft = Some(b);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use stellarr_client::voice::{Update, fixture};
    #[test]
    fn voice_board_assignment_and_mute_consent() {
        let mut s = ChatScene::connected(
            1100,
            680,
            "Stellarr".into(),
            "QA".into(),
            vec!["Ognisko".into()],
        );
        let mut v = fixture();
        v.select(Some(0));
        v.update(Update::Connected(1));
        s.voice = Some(v);
        s.event(Event::Key(Key::VoiceCommand(0)), 0);
        assert!(s.voice.as_ref().unwrap().muted && s.shell.media_open);
        s.voice.as_mut().unwrap().mute();
        s.event(Event::Key(Key::VoiceCommand(0)), 0);
        assert!(s.voice.as_ref().unwrap().muted);
        s.event(Event::Key(Key::VoiceCommand(0)), 0);
        assert!(!s.voice.as_ref().unwrap().muted);
        s.open_bindings();
        s.choose(2);
        let mut key = Bindings::default().0[0].clone().unwrap();
        assert!(s.record_key(&key));
        assert!(!s.tools.error.is_empty());
        key.code = "KeyG".into();
        assert!(s.record_key(&key));
        assert!(s.voice.as_ref().unwrap().keys.0[2].is_none());
        s.choose(5);
        assert!(
            matches!(s.take_action(),Some(Action::Chat(_,Op::Board(r))) if matches!(*r,R::Bindings(_)))
        );
    }
}
