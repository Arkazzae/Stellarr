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
            && self.room().mode.is_none()
            && self.room().draft.body.is_empty()
    }
    pub(crate) fn open_recorder(&mut self) {
        if !self.recorder_available() {
            return;
        }
        self.tools.show(
            "Wiadomość głosowa",
            &format!(
                "Do #{} · do 10 min. Przed wysłaniem możesz odsłuchać nagranie.",
                self.channel(self.active)
            ),
            vec![("Włącz mikrofon i nagraj".into(), Pick::Memo(Step::Start))],
        );
        self.tools.memo.target = Some(self.active);
    }
    pub(super) fn memo_choose(&mut self, step: Step) -> Option<Op> {
        let v = self.voice.as_ref()?;
        if v.current.is_some() {
            self.tools.error = "Zakończ rozmowę przed nagraniem lub odsłuchem.".into();
            return None;
        }
        match step {
            Step::Start
                if self.tools.memo.target == Some(self.active) && self.recorder_available() =>
            {
                match v.record() {
                    Ok(recording) => {
                        self.tools.show(
                            "● Nagrywanie",
                            "Mikrofon aktywny · Esc anuluje",
                            vec![("Zatrzymaj i sprawdź".into(), Pick::Memo(Step::Stop))],
                        );
                        self.tools.memo.target = Some(self.active);
                        self.tools.memo.recording = Some(recording);
                    }
                    Err(e) => self.tools.error = e.into(),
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
            _ => self.tools.error = "Zmieniono kanał lub szkic.".into(),
        }
        None
    }
    fn memo_review(&mut self) {
        let memo = std::mem::take(&mut self.tools.memo);
        let mut choices = vec![("Odsłuchaj".into(), Pick::Memo(Step::Preview))];
        let hint = if let Some(i) = memo.target {
            if i != self.active {
                return;
            }
            choices.push((
                format!("Wyślij do #{}", self.channel(i)),
                Pick::Memo(Step::Send),
            ));
            format!(
                "{:.1} s · nagranie lokalne",
                memo.clip.as_ref().unwrap().seconds()
            )
        } else {
            "Wiadomość głosowa".into()
        };
        self.tools.show("Odsłuch", &hint, choices);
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
                    "Odtwarzanie",
                    "",
                    vec![("Zatrzymaj".into(), Pick::Memo(Step::Pause))],
                );
                self.tools.memo = memo;
            }
            Err(e) => self.tools.error = e.into(),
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
            self.tools.title = format!("● Nagrywanie  {:02}:{:02}", time / 60, time % 60);
            if let Some(result) = recording.poll() {
                m.recording = None;
                match result {
                    Ok(clip) => {
                        m.clip = Some(clip);
                        self.memo_review();
                    }
                    Err(e) => self.tools.show("Nagranie przerwane", e, vec![]),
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
                self.tools.error = e.into();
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

impl ChatScene {
    pub fn play_row_memo(&mut self, i: usize) -> bool {
        let Some(m) = self.room().messages.get(i).and_then(|row| row.wire()) else {
            return false;
        };
        let [file] = &m.attachments[..] else {
            return false;
        };
        if !file.is_voice_message || self.live.is_none() {
            return false;
        }
        if self.voice.as_ref().is_none_or(|v| v.current.is_some()) {
            self.notice("Zakończ rozmowę przed odsłuchem.");
            return true;
        }
        let op = Op::Listen(m.id.clone(), file.id.clone());
        self.tools
            .show("Pobieranie nagrania", "", vec![run("Odtwórz", op)]);
        self.choose(0);
        true
    }
}
