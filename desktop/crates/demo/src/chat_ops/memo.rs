use super::*;
use stellarr_client::voice::memo::{Clip, Playback, Recording};

#[derive(Default)]
pub(super) struct Memo {
    recording: Option<Recording>,
    playback: Option<Playback>,
    clip: Option<Clip>,
    target: Option<usize>,
    /// When the scene next looks at the recording or the playback, in
    /// scene time: zero until the scene next moves on.
    next: u64,
    /// The recording's clock as last shown, and when it turned to that.
    shown: (u32, u64),
    /// Stop was pressed and the recording is closing.
    stopping: bool,
    /// When the playback should be over, in scene time.
    ends: Option<u64>,
}

/// While a job closes, or its time is up, the scene looks this often.
const CLOSE_MS: u64 = 20;

/// When to look at a recording next: as its clock turns over, a second
/// after it last did, then closely until it does, so the clock moves on
/// time and an idle window wakes once a second. `shown` is the clock as
/// last shown and when it turned to that.
fn recording_due(now: u64, shown: &mut (u32, u64), seconds: u32, stopping: bool) -> u64 {
    if seconds != shown.0 {
        *shown = (seconds, now);
    }
    let turn = shown.1 + 1000;
    if stopping || turn <= now {
        now + CLOSE_MS
    } else {
        turn
    }
}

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
                        let memo = &mut self.tools.memo;
                        memo.target = Some(self.active);
                        memo.recording = Some(recording);
                        // The first look shows second zero and starts its clock.
                        (memo.next, memo.shown, memo.stopping) = (0, (u32::MAX, 0), false);
                    }
                    Err(e) => self.tools.error = language::worker_message(e).into(),
                }
            }
            Step::Stop => {
                self.tools.memo.recording.as_ref()?.stop();
                self.tools.memo.stopping = true;
                self.tools.memo.next = 0;
            }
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
                (memo.next, memo.ends) = (0, None);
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
    /// Moves the recording's clock on and ends a recording or a playback
    /// that finished, then says when to look again, see
    /// [Self::memo_deadline].
    pub(crate) fn memo_tick(&mut self, now: u64) {
        let m = &mut self.tools.memo;
        if m.recording.is_none() && m.playback.is_none() {
            return;
        }
        if self.voice.as_ref().is_none_or(|v| v.current.is_some())
            || m.target.is_some_and(|i| i != self.active)
        {
            self.tools = Tools::default();
            return;
        }
        if let Some(recording) = &mut m.recording {
            let time = recording.elapsed();
            m.next = recording_due(now, &mut m.shown, time, m.stopping);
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
                return;
            }
        }
        if let Some(play) = &mut m.playback {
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
    }
    /// When the recording's clock next turns or a job is next looked at,
    /// so an idle window wakes for those frames alone.
    pub(crate) fn memo_deadline(&self) -> Option<u64> {
        let m = &self.tools.memo;
        (m.recording.is_some() || m.playback.is_some()).then_some(m.next)
    }
    pub(crate) fn blur_memo(&mut self) {
        if self.tools.memo.recording.is_some() || self.tools.memo.playback.is_some() {
            self.tools = Tools::default();
        }
    }
}

#[test]
fn a_recording_wakes_the_window_as_its_clock_turns() {
    // First look: second zero, shown from now, next look a second on.
    let mut shown = (u32::MAX, 0);
    assert_eq!(recording_due(5_000, &mut shown, 0, false), 6_000);
    assert_eq!(shown, (0, 5_000));
    // The clock has not turned yet: look again shortly, not every frame.
    assert_eq!(recording_due(6_000, &mut shown, 0, false), 6_020);
    // It turned: the next turn is a second after this one.
    assert_eq!(recording_due(6_020, &mut shown, 1, false), 7_020);
    assert_eq!(recording_due(6_500, &mut shown, 1, false), 7_020);
    // Stopped, the recording closes within moments.
    assert_eq!(recording_due(6_600, &mut shown, 1, true), 6_620);
}

#[test]
fn a_playback_wakes_the_window_each_second_and_at_its_end() {
    assert_eq!(playback_due(1_000, 3_500), 2_000);
    assert_eq!(playback_due(3_000, 3_500), 3_500);
    assert_eq!(playback_due(3_500, 3_500), 3_520);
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
