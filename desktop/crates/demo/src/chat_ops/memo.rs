use super::*;
use stellarr_client::voice::memo::{Clip, Playback, Recording};

#[derive(Default)]
pub(super) struct Memo {
    recording: Option<Recording>,
    playback: Option<Playback>,
    clip: Option<Clip>,
    target: Option<usize>,
}
#[derive(Clone, Copy)]
pub(super) enum Step {
    Start,
    Stop,
    Preview,
    Send,
    Pause,
}
impl ChatScene {
    pub(crate) fn recorder_available(&self) -> bool {
        self.live.is_some()
            && self.voice.as_ref().is_some_and(|v| v.current.is_none())
            && !self.no_text()
            && (self.panel.reply_target().is_some()
                || self.room().mode.is_none() && self.room().draft.body.is_empty())
    }
    pub(crate) fn open_recorder(&mut self) {
        if !self.recorder_available() {
            return;
        }
        self.tools.show(
            web!("attachment.voiceMessageLabel"),
            &tr_fmt!(
                "Do #{} · do 10 min. Przed wysłaniem możesz odsłuchać nagranie.",
                "To #{} · up to 10 min. Listen before sending.",
                "An #{} · bis 10 Min. Vor dem Senden anhören.",
                self.channel(self.active)
            ),
            vec![(
                tr!(
                    "Włącz mikrofon i nagraj",
                    "Enable mic and record",
                    "Mikrofon an und aufnehmen"
                )
                .into(),
                Pick::Memo(Step::Start),
            )],
        );
        self.tools.memo.target = Some(self.active);
    }
    pub(super) fn memo_choose(&mut self, step: Step) -> Option<Op> {
        let v = self.voice.as_ref()?;
        if v.current.is_some() {
            self.tools.error = tr!(
                "Zakończ rozmowę przed nagraniem lub odsłuchem.",
                "End the call before recording or listening.",
                "Vor Aufnahme oder Wiedergabe auflegen."
            )
            .into();
            return None;
        }
        match step {
            Step::Start
                if self.tools.memo.target == Some(self.active) && self.recorder_available() =>
            {
                match v.record() {
                    Ok(recording) => {
                        self.tools.show(
                            tr!("● Nagrywanie", "● Recording", "● Aufnahme"),
                            tr!(
                                "Mikrofon aktywny · Esc anuluje",
                                "Mic active · Esc cancels",
                                "Mikrofon aktiv · Esc bricht ab"
                            ),
                            vec![(
                                tr!(
                                    "Zatrzymaj i sprawdź",
                                    "Stop and review",
                                    "Stoppen und prüfen"
                                )
                                .into(),
                                Pick::Memo(Step::Stop),
                            )],
                        );
                        self.tools.memo.target = Some(self.active);
                        self.tools.memo.recording = Some(recording);
                    }
                    Err(e) => self.tools.error = language::worker_message(e).into(),
                }
            }
            Step::Stop => self.tools.memo.recording.as_ref()?.stop(),
            Step::Preview => self.memo_play(),
            Step::Pause => {
                self.tools.memo.playback = None;
                self.memo_review();
            }
            Step::Send
                if self.tools.memo.target == Some(self.active) && self.recorder_available() =>
            {
                return Some(Op::Voice(
                    self.tools.memo.clip.clone()?,
                    self.tools.nonce.clone(),
                ));
            }
            _ => {
                self.tools.error = tr!(
                    "Zmieniono kanał lub szkic.",
                    "Channel or draft changed.",
                    "Kanal oder Entwurf geändert."
                )
                .into()
            }
        }
        None
    }
    fn memo_review(&mut self) {
        let memo = std::mem::take(&mut self.tools.memo);
        let mut choices = vec![(
            tr!("Odsłuchaj", "Listen", "Anhören").into(),
            Pick::Memo(Step::Preview),
        )];
        let hint = if let Some(i) = memo.target {
            if i != self.active {
                return;
            }
            choices.push((
                if self.tools.thread.is_some() {
                    tr!("Wyślij w wątku", "Send in thread", "Im Thread senden").into()
                } else {
                    tr_fmt!(
                        "Wyślij do #{}",
                        "Send to #{}",
                        "An #{} senden",
                        self.channel(i)
                    )
                },
                Pick::Memo(Step::Send),
            ));
            tr_fmt!(
                "{:.1} s · nagranie lokalne",
                "{:.1} s · local recording",
                "{:.1} s · lokale Aufnahme",
                memo.clip.as_ref().unwrap().seconds()
            )
        } else {
            web!("attachment.voiceMessageLabel").into()
        };
        self.tools
            .show(tr!("Odsłuch", "Playback", "Wiedergabe"), &hint, choices);
        self.tools.memo = memo;
    }
    pub(super) fn memo_play(&mut self) {
        let Some(v) = self.voice.as_ref() else { return };
        let Some(clip) = self.tools.memo.clip.clone() else {
            return;
        };
        match v.play_clip(clip) {
            Ok(playback) => {
                let mut memo = std::mem::take(&mut self.tools.memo);
                memo.playback = Some(playback);
                self.tools.show(
                    web!("srv.sounds.playback"),
                    "",
                    vec![(
                        web!("settings.soundPreviewStop").into(),
                        Pick::Memo(Step::Pause),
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
    pub(crate) fn memo_tick(&mut self) -> bool {
        let m = &mut self.tools.memo;
        if m.recording.is_none() && m.playback.is_none() {
            return false;
        }
        if self.voice.as_ref().is_none_or(|v| v.current.is_some())
            || m.target.is_some_and(|i| i != self.active)
        {
            self.tools = Tools::default();
            return false;
        }
        if let Some(recording) = &mut m.recording {
            let time = recording.elapsed();
            self.tools.title = tr_fmt!(
                "● Nagrywanie  {:02}:{:02}",
                "● Recording  {:02}:{:02}",
                "● Aufnahme  {:02}:{:02}",
                time / 60,
                time % 60
            );
            if let Some(result) = recording.poll() {
                m.recording = None;
                match result {
                    Ok(clip) => {
                        m.clip = Some(clip);
                        self.memo_review();
                    }
                    Err(e) => self.tools.show(
                        tr!(
                            "Nagranie przerwane",
                            "Recording interrupted",
                            "Aufnahme unterbrochen"
                        ),
                        e,
                        vec![],
                    ),
                }
                return false;
            }
        }
        if let Some(play) = &mut m.playback
            && let Some(result) = play.poll()
        {
            m.playback = None;
            self.memo_review();
            if let Err(e) = result {
                self.tools.error = language::worker_message(e).into();
            }
            return false;
        }
        true
    }
    pub(crate) fn blur_memo(&mut self) {
        if self.tools.memo.recording.is_some() || self.tools.memo.playback.is_some() {
            self.tools = Tools::default();
        }
    }
}

#[test]
fn thread_recording_review_keeps_target_without_recording_audio() {
    let mut scene = ChatScene::connected(680, 700, "Room".into(), "Me".into(), vec!["one".into()]);
    scene.voice = Some(stellarr_client::voice::fixture());
    scene.rooms[0].draft.insert("channel draft");
    scene.open_thread(0, "root".into(), true);
    let Some(Action::Lookup(0, token, _)) = scene.take_action() else {
        panic!()
    };
    scene.lookup_result(
        0,
        token,
        ResultView::Thread(
            "root".into(),
            vec![Wire {
                id: "root".into(),
                content: "topic".into(),
                ..Default::default()
            }],
        ),
    );
    scene.thread_menu();
    let index = scene
        .tools
        .choices
        .iter()
        .position(|(_, p)| matches!(p, Pick::ThreadVoice))
        .unwrap();
    scene.choose(index);
    scene.tools.memo.clip = Some(stellarr_client::voice::memo::synthetic_voice_message());
    scene.memo_review();
    scene.choose(1);
    let Some(Action::Chat(0, Op::ThreadPost(root, op))) = scene.take_action() else {
        panic!()
    };
    assert_eq!(root, "root");
    assert!(matches!(*op, Op::Voice(..)));
    scene.chat_result(0, ResultView::Done);
    assert_eq!(scene.room().draft.body, "channel draft");
    assert!(scene.panel.reading());
}
#[test]
fn a_voice_message_cancels_only_before_its_post() {
    let mut scene = ChatScene::connected(680, 700, "Room".into(), "Me".into(), vec!["one".into()]);
    scene.voice = Some(stellarr_client::voice::fixture());
    // A recorded message on review, sent: its file uploads, then it posts.
    let send = |scene: &mut ChatScene| {
        scene.tools.memo.target = Some(scene.active);
        scene.tools.memo.clip = Some(stellarr_client::voice::memo::synthetic_voice_message());
        scene.memo_review();
        scene.choose(1);
        assert!(matches!(
            scene.take_action(),
            Some(Action::Chat(0, Op::Voice(..)))
        ));
    };
    for click in [false, true] {
        send(&mut scene);
        if click {
            let button = scene.transfer_button();
            scene.event(Event::Move(button.x + 5, button.y + 5), 0);
            scene.event(Event::Down, 0);
            scene.event(Event::Up, 0);
        } else {
            scene.event(Event::Key(Key::Escape), 0);
        }
        assert_eq!(
            scene.take_action(),
            Some(Action::Chat(0, Op::CancelTransfer))
        );
        assert!(scene.tools.busy);
        scene.chat_result(0, ResultView::Cancelled);
        assert!(!scene.tools.is_open());
    }
    send(&mut scene);
    scene.chat_result(0, ResultView::Posting);
    scene.event(Event::Key(Key::Escape), 0);
    assert!(scene.take_action().is_none());
    assert!(scene.tools.busy);
    scene.chat_result(0, ResultView::Done);
    assert!(!scene.tools.is_open());
}
