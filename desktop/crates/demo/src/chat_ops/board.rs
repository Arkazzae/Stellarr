use super::*;
mod pads;
pub(crate) use pads::{Part, Soundboard};
use stellarr_client::voice::board::{Board, Sound, View};

impl ChatScene {
    /// An answer nobody else was waiting for: the settings and the server's
    /// settings take their own.
    pub(super) fn board_view(&mut self, view: View) {
        match view {
            View::Board(board) => self.take_sounds(Ok(board)),
            View::Audible(on) => {
                if let Some(v) = self.voice.as_mut() {
                    v.set_board_arrivals(on)
                }
            }
            _ => {}
        }
    }
    /// Whether what has the keyboard keeps the talk key, however it is held:
    /// a password, a recovery code or another field for a secret. Anywhere
    /// else it works as on the web, over a card or a dialog too, but for a
    /// single key where something is typed. The fields are the main window's,
    /// so it always works over the stage in its own.
    pub fn block_talk(&self) -> bool {
        !self.in_popout()
            && (self.social.private_fields()
                || self.tools_secret()
                || self.account_sheet_in_front() && self.account_sheet_secret())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use stellarr_client::voice::{Update, fixture};
    #[test]
    fn voice_shortcuts_mute_and_unmute_from_the_first_press() {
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
        // Whatever is on screen: beside the room, and over the messages.
        for messages in [false, true] {
            s.social.open = messages;
            for on in [true, false] {
                s.event(Event::Key(Key::VoiceCommand(0)), 0);
                assert_eq!(s.voice.as_ref().unwrap().muted, on);
                s.event(Event::Key(Key::VoiceCommand(1)), 0);
                assert_eq!(s.voice.as_ref().unwrap().deaf, on);
            }
        }
        assert!(!s.shell.media_open, "they open nothing");
    }
    /// The talk key works over a dialog, where a single one is typed in a
    /// field, and a field for a secret keeps even one held with Ctrl.
    #[test]
    fn voice_talk_key_is_kept_by_a_field_for_a_secret_alone() {
        let mut s = ChatScene::writing(
            1100,
            680,
            "Stellarr".into(),
            "QA".into(),
            vec!["ogólny".into()],
        );
        assert!(s.typing(), "the message field has the keyboard");
        let rows = vec![
            ("Zapisz".to_owned(), Pick::Copy("x".into())),
            ("Kod".to_owned(), Pick::Field(0)),
        ];
        s.tools.show("", "", rows);
        s.tools.form.fields = vec![Draft::default()];
        let keeps = |s: &ChatScene| (s.typing(), s.block_talk());
        assert_eq!(keeps(&s), (false, false));
        s.event(Event::Tab { reverse: false }, 0);
        assert_eq!(keeps(&s), (true, false));
        s.tools.form.private = true;
        s.event(Event::Tab { reverse: false }, 0);
        assert_eq!(keeps(&s), (true, true));
        s.event(Event::Key(Key::Up), 0);
        assert_eq!(keeps(&s), (false, false));
    }
}
