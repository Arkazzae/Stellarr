use super::*;
use std::collections::VecDeque;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::task::JoinSet;

#[derive(Clone, Debug)]
pub(super) enum Action {
    Send(String),
    Preview(Pcm),
    /// Ends the audition, leaving the room's clips playing.
    Unpreview,
    Stop,
}
#[derive(Clone, Debug)]
pub(in crate::voice) struct Controls {
    pub volume: u8,
    pub arrivals: bool,
    seq: u64,
    action: Action,
}
impl Controls {
    pub fn fresh(volume: u8, arrivals: bool) -> Self {
        Self {
            volume,
            arrivals,
            ..Default::default()
        }
    }
}
impl Default for Controls {
    fn default() -> Self {
        Self {
            volume: 100,
            arrivals: false,
            seq: 0,
            action: Action::Stop,
        }
    }
}
impl Controller {
    pub fn board_volume(&self) -> u8 {
        self.board.volume
    }
    pub fn board_arrivals(&self) -> bool {
        self.board.arrivals
    }
    /// The soundboard's level, kept like every other voice setting.
    pub fn set_board_volume(&mut self, volume: u8) {
        if volume == 0 {
            self.playing.clear()
        }
        self.board_level = volume.min(100);
        self.board.volume = self.board_level;
        self.send();
    }
    /// Whether people's arrivals and leaves are heard.
    pub fn set_board_arrivals(&mut self, on: bool) {
        self.board.arrivals = on;
        self.send();
    }
    pub fn board_progress(&self, id: &str) -> Option<f32> {
        let (_, start, len) = self.playing.iter().find(|(sound, _, _)| sound == id)?;
        let fraction = start.elapsed().as_secs_f32() / len.as_secs_f32();
        (fraction < 1.).then_some(fraction)
    }
    pub fn board_animating(&self) -> bool {
        self.playing
            .iter()
            .any(|(_, start, len)| start.elapsed() < *len)
    }
    /// Stops the audition a call plays, and only it: the room's clips play
    /// on, as the web's preview stops only itself.
    pub fn board_unpreview(&mut self) {
        self.board_command(Action::Unpreview)
    }
    fn board_command(&mut self, action: Action) {
        self.board.seq += 1;
        self.board.action = action;
        self.send();
    }
    pub fn board_cooldown(&self) -> u64 {
        self.board_next.map_or(0, |t| {
            t.saturating_duration_since(Instant::now())
                .as_millis()
                .div_ceil(1000) as u64
        })
    }
    pub fn board_play(&mut self, id: &str, b: &Board) -> ResultWire<()> {
        if self.current.is_none()
            || self.direct
            || !b.can_play
            || !b.sounds.iter().any(|s| s.id == id && s.valid())
        {
            return Err("Dołącz do kanału głosowego z uprawnieniem do odtwarzania.");
        }
        if self.board_cooldown() > 0 {
            return Err("Odczekaj chwilę przed kolejnym dźwiękiem.");
        }
        if b.settings.rate_limited {
            self.board_next = Some(Instant::now() + Duration::from_secs(5))
        }
        self.board_command(Action::Send(id.into()));
        Ok(())
    }
    pub fn board_preview(&mut self, pcm: Pcm) -> ResultWire<Option<memo::Playback>> {
        if self.deaf || self.board.volume == 0 {
            return Err("Włącz dźwięk i zwiększ głośność.");
        }
        if self.current.is_none() {
            return self.play_sound(pcm, self.board.volume).map(Some);
        }
        if !self.connected || self.direct {
            return Err("Podgląd niedostępny w tej rozmowie.");
        }
        self.board_command(Action::Preview(pcm));
        Ok(None)
    }
    /// Plays a join sound for its chooser alone, in a call as well as
    /// outside one, on the chosen speaker.
    pub fn join_preview(&self, pcm: Pcm) -> ResultWire<memo::Playback> {
        self.play_beside(pcm, self.board_level)
    }
}
pub(in crate::voice) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}
/// A clip somebody plays for the room, known from the word of it until its
/// end, heard here or not.
#[derive(Clone, Debug)]
pub struct Play {
    pub user: String,
    pub glyph: String,
    pub name: String,
    end: Instant,
    /// The same end on the clock of whoever shows it, once that saw it.
    until: Option<u64>,
}
impl Play {
    pub fn new(user: &str, glyph: &str, name: &str, end: Instant) -> Self {
        Self {
            user: user.into(),
            glyph: glyph.into(),
            name: name.into(),
            end,
            until: None,
        }
    }
}
impl Controller {
    /// The clip this person plays, the latest of those under way.
    pub fn playing_by(&self, user: &str) -> Option<&Play> {
        self.plays.iter().rev().find(|p| p.user == user)
    }
    pub(in crate::voice) fn play_told(&mut self, play: Play) {
        let now = Instant::now();
        self.plays.retain(|p| p.end > now);
        if self.plays.len() < 64 && play.end > now {
            self.plays.push(play)
        }
    }
    /// Takes away the plays that are over. True when one went.
    pub fn expire_plays(&mut self, now: u64) -> bool {
        let clock = Instant::now();
        let before = self.plays.len();
        self.plays.retain_mut(|p| {
            let left = p.end.saturating_duration_since(clock).as_millis() as u64;
            *p.until.get_or_insert(now + left) > now
        });
        self.plays.len() != before
    }
    pub fn plays_deadline(&self) -> Option<u64> {
        self.plays.iter().filter_map(|p| p.until).min()
    }
}
/// How far the server's clock is ahead of this one, by its answer `now` to a
/// question asked at `before`.
pub(in crate::voice) fn ahead(now: i64, before: i64) -> i64 {
    now.saturating_sub((before + now_ms()) / 2)
}
struct Playing {
    id: Option<String>,
    pcm: Pcm,
    start: Instant,
    arrival: bool,
    offset: usize,
    /// Your own audition, not a clip played for the room.
    preview: bool,
}
#[derive(Default)]
pub(in crate::voice) struct Stage {
    pub started: Vec<(String, Instant, Duration)>,
    /// Who plays what, told since this was last taken.
    pub told: Vec<Play>,
    voices: Vec<Playing>,
    jobs: JoinSet<ResultWire<Playing>>,
    seen: VecDeque<String>,
    pending: VecDeque<u64>,
    controls: Controls,
    clock: i64,
}
impl Stage {
    pub fn clock(&mut self, now: i64, before: i64) {
        self.clock = ahead(now, before)
    }
    /// The call has another connection to the hub, which answers none of the
    /// last one's calls; `clock` is what it said of its own.
    pub fn renew(&mut self, clock: Option<i64>) {
        self.pending.clear();
        self.clock = clock.unwrap_or(self.clock);
    }
    pub fn response(&mut self, f: &Value) -> bool {
        let Some(id) = f["id"].as_u64() else {
            return false;
        };
        if !matches!(f["type"].as_str(), Some("error" | "result")) {
            return false;
        }
        let found = self.pending.contains(&id);
        self.pending.retain(|i| *i != id);
        found
    }
    fn stop(&mut self) {
        self.jobs = JoinSet::new();
        self.voices.clear()
    }
    pub fn apply(&mut self, c: &Controls, deaf: bool) -> Option<String> {
        let changed = c.seq != self.controls.seq;
        let muted = self.controls.arrivals && !c.arrivals;
        self.controls = c.clone();
        if deaf || c.volume == 0 || muted {
            self.stop()
        }
        if changed {
            match &c.action {
                Action::Send(id) if self.pending.len() < 8 => return Some(id.clone()),
                Action::Preview(pcm) if !deaf && c.volume > 0 => {
                    // One audition at a time; the room's clips play on.
                    self.voices.retain(|v| !v.preview);
                    self.voices.push(Playing {
                        id: None,
                        pcm: pcm.clone(),
                        start: Instant::now(),
                        arrival: false,
                        offset: 0,
                        preview: true,
                    });
                }
                Action::Unpreview => self.voices.retain(|v| !v.preview),
                Action::Stop => self.stop(),
                _ => {}
            }
        }
        None
    }
    pub fn request(&mut self, id: u64) {
        self.pending.push_back(id)
    }
    /// A clip that starts in the room, once, and when it does on this clock.
    /// Who plays it is told, whether it is heard here or not; someone's join
    /// sound is no play of theirs.
    fn starting(&mut self, data: &Value, arrival: bool) -> Option<(Sound, Instant)> {
        let id = data["playbackId"].as_str().filter(|id| valid_id(id))?;
        if self.seen.iter().any(|p| p == id) {
            return None;
        }
        let start = data["startsAtUnixMs"].as_i64()?;
        let sound: Sound = serde_json::from_value(data["sound"].clone()).ok()?;
        let len = sound.trim_end_seconds - sound.trim_start_seconds;
        if !sound.valid() || arrival && len > 5.01 {
            return None;
        }
        let delay = start.saturating_sub(now_ms()).saturating_sub(self.clock);
        if !(-15000..=3000).contains(&delay) {
            return None;
        }
        let start = Instant::now()
            .checked_add(Duration::from_millis(delay.max(0) as u64))
            .and_then(|i| i.checked_sub(Duration::from_millis((-delay).max(0) as u64)))?;
        if self.seen.len() >= 64 {
            self.seen.pop_front();
        }
        self.seen.push_back(id.into());
        if !arrival
            && self.told.len() < 64
            && let Some(user) = data["triggeredByUserId"].as_str()
        {
            let end = start + Duration::from_secs_f64(len);
            self.told
                .push(Play::new(user, &sound.glyph, &sound.name, end))
        }
        Some((sound, start))
    }
    pub fn event(&mut self, api: &Api, data: &Value, arrival: bool, deaf: bool) {
        let Some((sound, start)) = self.starting(data, arrival) else {
            return;
        };
        if deaf
            || self.controls.volume == 0
            || arrival && !self.controls.arrivals
            || self.jobs.len() + self.voices.len() >= 4
        {
            return;
        }
        let api = api.clone();
        self.jobs.spawn(async move {
            Ok(Playing {
                id: (!arrival).then(|| sound.id.clone()),
                pcm: sound.samples(&api).await?,
                start,
                offset: 0,
                arrival,
                preview: false,
            })
        });
    }
    /// Adds the next 20 ms of every clip due by `now`, left and right.
    pub fn mix(&mut self, frame: &mut [audio::sound::Pair; audio::N], now: Instant) -> bool {
        while let Some(done) = self.jobs.try_join_next() {
            if let Ok(Ok(mut voice)) = done {
                voice.offset =
                    (now.saturating_duration_since(voice.start).as_micros() * 48 / 1000) as usize;
                self.voices.push(voice)
            }
        }
        let mut active = false;
        self.voices.retain_mut(|v| {
            if v.arrival && !self.controls.arrivals || v.offset >= v.pcm.0.len() {
                return false;
            }
            if v.start > now {
                return true;
            }
            if let Some(id) = v.id.take() {
                self.started
                    .push((id, v.start, Duration::from_secs_f64(v.pcm.seconds())))
            }
            let len = audio::N.min(v.pcm.0.len() - v.offset);
            let level = self.controls.volume as f32 / 100.;
            for (pair, x) in frame.iter_mut().zip(&v.pcm.0[v.offset..v.offset + len]) {
                pair[0] += x[0] * level;
                pair[1] += x[1] * level;
            }
            active = true;
            v.offset += len;
            v.offset < v.pcm.0.len()
        });
        active
    }
}
#[cfg(test)]
impl Stage {
    /// A board that plays `pcm` to you alone at `volume`.
    pub fn auditioning(pcm: Pcm, volume: u8) -> Self {
        let mut board = Self::default();
        let controls = Controls {
            volume,
            seq: 1,
            action: Action::Preview(pcm),
            ..Default::default()
        };
        board.apply(&controls, false);
        board
    }
}
#[test]
fn scheduled_local_mix_tracks_volume_and_stops() {
    let mut board = Stage::default();
    let mut c = Controls {
        seq: 1,
        action: Action::Preview(Pcm(vec![[0.25, 0.5]; audio::N * 3].into())),
        ..Default::default()
    };
    board.apply(&c, false);
    let mut frame = [[0.; 2]; audio::N];
    assert!(board.mix(&mut frame, Instant::now()));
    assert_eq!(frame[0], [0.25, 0.5]);
    c.volume = 50;
    board.apply(&c, false);
    frame.fill([0.; 2]);
    assert!(board.mix(&mut frame, Instant::now()));
    assert_eq!(frame[0], [0.125, 0.25]);
    board.apply(&c, true);
    assert!(!board.mix(&mut frame, Instant::now()));
    board.request(85);
    assert!(!board.response(&json!({"type":"error","id":13})));
    assert!(board.response(&json!({"type":"error","id":85})));
}

/// Who plays what is told once for each clip of the room, and not for a join
/// sound or a clip that is long over.
#[test]
fn tells_who_plays_a_clip_for_the_room() {
    let mut board = Stage::default();
    let clip = |id: &str, ago: i64| {
        json!({"playbackId":id,"triggeredByUserId":"ola","startsAtUnixMs":now_ms() - ago,"sound":{
            "id":"clip","name":"Oklaski","glyph":"👏","url":"/assets/abc",
            "durationSeconds":4.0,"trimStartSeconds":1.0,"trimEndSeconds":3.0,
        }})
    };
    assert!(board.starting(&clip("a", 0), false).is_some());
    assert!(board.starting(&clip("a", 0), false).is_none());
    assert!(board.starting(&clip("b", 0), true).is_some());
    assert!(board.starting(&clip("c", 60_000), false).is_none());
    let [play] = &board.told[..] else {
        panic!("one play")
    };
    assert_eq!((play.user.as_str(), play.glyph.as_str()), ("ola", "👏"));
    let left = play.end.saturating_duration_since(Instant::now());
    assert!(left <= Duration::from_secs(2) && left > Duration::from_secs(1));
}

#[test]
fn an_audition_stops_alone_and_leaves_the_rooms_clips() {
    let mut board = Stage::default();
    let start = Instant::now();
    board.voices.push(Playing {
        id: Some("room".into()),
        pcm: Pcm(vec![[0.5, 0.25]; audio::N * 3].into()),
        start,
        arrival: false,
        offset: 0,
        preview: false,
    });
    let mut c = Controls {
        seq: 1,
        action: Action::Preview(Pcm(vec![[0.25, 0.5]; audio::N * 3].into())),
        ..Default::default()
    };
    board.apply(&c, false);
    let mut frame = [[0.; 2]; audio::N];
    assert!(board.mix(&mut frame, Instant::now()));
    assert_eq!(frame[0], [0.75, 0.75]);
    // A second audition takes the first one's place.
    c.seq = 2;
    c.action = Action::Preview(Pcm(vec![[0.125, 0.]; audio::N * 3].into()));
    board.apply(&c, false);
    frame.fill([0.; 2]);
    assert!(board.mix(&mut frame, Instant::now()));
    assert_eq!(frame[0], [0.625, 0.25]);
    // Stopping it leaves the room's clip playing.
    c.seq = 3;
    c.action = Action::Unpreview;
    board.apply(&c, false);
    frame.fill([0.; 2]);
    assert!(board.mix(&mut frame, Instant::now()));
    assert_eq!(frame[0], [0.5, 0.25]);
}

#[test]
#[ignore = "short detached mixer timing"]
fn mixer_bench() {
    let pcm = Pcm(vec![[0.; 2]; audio::N * 500].into());
    for voices in [0, 1, 4] {
        let mut board = Stage::default();
        let start = Instant::now();
        for _ in 0..voices {
            board.voices.push(Playing {
                id: None,
                pcm: pcm.clone(),
                start,
                arrival: false,
                offset: 0,
                preview: false,
            })
        }
        let mut durations = [Duration::ZERO; 500];
        for t in &mut durations {
            let mut frame = std::hint::black_box([[0.; 2]; audio::N]);
            let now = Instant::now();
            let active = board.mix(&mut frame, now);
            *t = now.elapsed();
            assert_eq!(active, voices > 0);
            std::hint::black_box(frame);
        }
        durations.sort_unstable();
        eprintln!(
            "{voices} clips / 20 ms, median {:?}, p95 {:?}",
            durations[250], durations[475]
        );
    }
}
