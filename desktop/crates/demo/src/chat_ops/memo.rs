//! Listening to a received voice message from the panel's file list, where
//! no player stands beside it.
use super::*;
use stellarr_client::voice::memo::{Clip, Playback};

#[derive(Default)]
pub(super) struct Memo {
    playback: Option<Playback>,
    clip: Option<Clip>,
    /// When the scene next looks at the playback, in scene time: zero until
    /// the scene next moves on.
    next: u64,
    /// When the playback should be over, in scene time.
    ends: Option<u64>,
}

/// Once its time is up, the scene looks at a playback this often.
const CLOSE_MS: u64 = 20;

/// When to look at a playback next: once a second, for a player that
/// stopped early on a device's error, and closely once it should be over.
fn playback_due(now: u64, ends: u64) -> u64 {
    if now >= ends {
        now + CLOSE_MS
    } else {
        ends.min(now + 1000)
    }
}
#[derive(Clone, Copy)]
pub(super) enum Step {
    Play,
    Stop,
}
impl ChatScene {
    pub(super) fn memo_choose(&mut self, step: Step) {
        let Some(v) = self.voice.as_ref() else {
            return;
        };
        if v.current.is_some() {
            self.tools.error = tr!(
                "Zakończ rozmowę przed odsłuchem.",
                "End the call before listening.",
                "Vor der Wiedergabe auflegen."
            )
            .into();
            return;
        }
        match step {
            Step::Play => self.memo_play(),
            Step::Stop => {
                self.tools.memo.playback = None;
                self.memo_review();
            }
        }
    }
    fn memo_review(&mut self) {
        let memo = std::mem::take(&mut self.tools.memo);
        self.tools.show(
            tr!("Odsłuch", "Playback", "Wiedergabe"),
            web!("attachment.voiceMessageLabel"),
            vec![(
                tr!("Odsłuchaj", "Listen", "Anhören").into(),
                Pick::Memo(Step::Play),
            )],
        );
        self.tools.memo = memo;
    }
    fn memo_play(&mut self) {
        let Some(v) = self.voice.as_ref() else { return };
        let Some(clip) = self.tools.memo.clip.clone() else {
            return;
        };
        match v.play_clip(clip, 0.) {
            Ok(playback) => {
                let mut memo = std::mem::take(&mut self.tools.memo);
                memo.playback = Some(playback);
                (memo.next, memo.ends) = (0, None);
                self.tools.show(
                    web!("srv.sounds.playback"),
                    "",
                    vec![(
                        web!("settings.soundPreviewStop").into(),
                        Pick::Memo(Step::Stop),
                    )],
                );
                self.tools.memo = memo;
            }
            Err(e) => self.tools.error = language::worker_message(e).into(),
        }
    }
    pub(super) fn receive_memo(&mut self, clip: Clip) {
        self.tools.memo = Memo {
            clip: Some(clip),
            ..Memo::default()
        };
        self.memo_play()
    }
    /// Ends a playback that finished, then says when to look again, see
    /// [Self::memo_deadline].
    pub(crate) fn memo_tick(&mut self, now: u64) {
        let m = &mut self.tools.memo;
        let Some(play) = &mut m.playback else {
            return;
        };
        if self.voice.as_ref().is_none_or(|v| v.current.is_some()) {
            self.tools = Tools::default();
            return;
        }
        if let Some(result) = play.poll() {
            m.playback = None;
            self.memo_review();
            if let Err(e) = result {
                self.tools.error = language::worker_message(e).into();
            }
            return;
        }
        let length = m.clip.as_ref().map_or(0., Clip::seconds);
        let ends = *m.ends.get_or_insert(now + (length * 1000.).ceil() as u64);
        m.next = playback_due(now, ends);
    }
    /// When the playback is next looked at, so an idle window wakes for
    /// that frame alone.
    pub(crate) fn memo_deadline(&self) -> Option<u64> {
        let m = &self.tools.memo;
        m.playback.is_some().then_some(m.next)
    }
}

#[test]
fn a_playback_wakes_the_window_each_second_and_at_its_end() {
    assert_eq!(playback_due(1_000, 3_500), 2_000);
    assert_eq!(playback_due(3_000, 3_500), 3_500);
    assert_eq!(playback_due(3_500, 3_500), 3_520);
}
