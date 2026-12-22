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
    /// Whether a card, the search or a private field keeps the talk key. They
    /// are the main window's, so it always works over the stage in its own.
    pub fn block_talk(&self) -> bool {
        !self.in_popout()
            && (self.shell.card.is_some() || self.tools.is_open() || self.social.private_fields())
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
}
