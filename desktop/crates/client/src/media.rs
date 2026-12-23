//! Videos, voice notes and sound files that play where they sit in a
//! message, as on the web. A press of play fetches the file, which plays
//! while it comes; before that a small sound is fetched once, for its
//! waveform. Sound decodes here, without FFmpeg, for Opus and Vorbis in Ogg
//! or WebM, WAV, MP3, AAC and ALAC; a video plays through the FFmpeg shipped
//! with the app, as the call's pictures do, or the system's for a codec only
//! that one reads, and so does a sound nothing here reads. Several may play
//! at once, as on the web.
pub mod fetch;
pub(crate) mod incoming;
pub(crate) mod layout;
#[cfg(test)]
pub(crate) mod made;
pub mod peaks;
pub mod playback;
#[cfg(test)]
pub(crate) mod serve;
pub(crate) mod waves;

pub use crate::voice::{
    clip::{Picture, Spool},
    input::Input,
    player::Route,
};
pub use fetch::{Fetched, Source, playable};
pub use incoming::Reading;
pub use playback::{Playback, Step, clock};
pub use waves::{MAX as MAX_WAVE, Wave};

use crate::voice::{
    clip,
    player::{self, Bytes},
};
use incoming::Halt;
use std::{sync::Arc, thread::JoinHandle};

type ResultWire<T> = Result<T, &'static str>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Sound,
    Video,
}
impl Kind {
    /// The kind a content type plays as, if it plays at all.
    pub fn of(content_type: &str) -> Option<Self> {
        if content_type.starts_with("video/") {
            Some(Self::Video)
        } else if content_type.starts_with("audio/") {
            Some(Self::Sound)
        } else {
            None
        }
    }
}

enum Engine {
    /// With what ends its waits for a file still on its way.
    Sound(player::Feed, Option<Halt>),
    Video(Box<clip::Player>),
}
impl Engine {
    fn position(&self) -> f64 {
        match self {
            Self::Sound(feed, _) => feed.position(),
            Self::Video(video) => video.position(),
        }
    }
    fn pause(&mut self, paused: bool) {
        match self {
            Self::Sound(feed, _) => feed.pause(paused),
            Self::Video(video) => video.pause(paused),
        }
    }
    fn level(&self, level: f32) {
        match self {
            Self::Sound(feed, _) => feed.level(level),
            Self::Video(video) => video.level(level),
        }
    }
    fn sounds(&self) -> bool {
        match self {
            Self::Sound(feed, _) => feed.sounds(),
            Self::Video(video) => video.sounds(),
        }
    }
    fn poll(&mut self) -> Option<ResultWire<()>> {
        match self {
            Self::Sound(feed, _) => feed.poll(),
            Self::Video(video) => video.poll(),
        }
    }
    /// Whether it failed because no more of the file came.
    fn lost(&self) -> bool {
        match self {
            Self::Sound(_, halt) => {
                let file = halt.as_ref().map(Halt::reading);
                file.is_some_and(|file| file.broke().is_some())
            }
            Self::Video(video) => video.lost(),
        }
    }
}

/// A sound being measured.
type Measure = JoinHandle<Option<Wave>>;

/// One file's player: the controls' state, the fetched file and the engine
/// that plays it.
pub struct Clip {
    pub kind: Kind,
    pub state: Playback,
    source: Option<Source>,
    engine: Option<Engine>,
    /// Where the engine's sound goes; none plays a video silently.
    route: Option<Route>,
    measure: Option<Measure>,
    /// Its measuring was begun, whatever came of it.
    measured: bool,
    /// The bars, once the file has been measured.
    pub peaks: Option<Vec<f32>>,
    /// The newest video picture.
    pub picture: Option<Picture>,
    /// A video engine started and has not shown its first picture yet, as
    /// after a seek while paused.
    awaiting: bool,
}

impl Clip {
    pub fn new(kind: Kind, duration: Option<f64>) -> Self {
        Self {
            kind,
            state: Playback::new(duration),
            source: None,
            engine: None,
            route: None,
            measure: None,
            measured: false,
            peaks: None,
            picture: None,
            awaiting: false,
        }
    }
    /// Play or pause. True when the file is to be fetched first.
    pub fn toggle(&mut self, route: Option<Route>) -> bool {
        let step = self.state.toggle(self.source.is_some());
        if step == Step::Fetch {
            return true;
        }
        self.apply(step, route);
        false
    }
    /// The file came, or began to, or did not, after a press of play.
    pub fn arrived(&mut self, result: ResultWire<Source>, route: Option<Route>) {
        if !self.state.loading {
            return;
        }
        match result {
            Ok(source) => {
                self.source = Some(source);
                self.measure();
                let step = self.state.arrived();
                self.apply(step, route);
            }
            Err(fetch::UNPLAYABLE) => self.state.error(),
            Err(_) => self.state.fetch_failed(),
        }
    }
    /// Measures the sound once all of it is here, unless its bars are known.
    fn measure(&mut self) {
        if self.measured || self.peaks.is_some() || self.kind != Kind::Sound {
            return;
        }
        let source = self.source.clone();
        let measure = match source {
            Some(Source::Sound(bytes)) => {
                std::thread::spawn(move || waves::measured(Bytes::Here(&bytes)))
            }
            Some(Source::Coming(file)) if file.whole() => {
                std::thread::spawn(move || waves::measured(Bytes::Coming(&file)))
            }
            _ => return,
        };
        self.measure = Some(measure);
        self.measured = true;
    }
    /// What was measured of the sound.
    pub fn learn(&mut self, wave: Wave) {
        self.state.learn_duration(wave.seconds);
        self.peaks = Some(wave.peaks);
    }
    pub fn seek(&mut self, seconds: f64, route: Option<Route>) {
        let step = self.state.seek(seconds);
        self.apply(step, route);
    }
    pub fn change_volume(&mut self, level: f64) {
        self.state.change_volume(level);
        self.level();
    }
    pub fn toggle_mute(&mut self) {
        self.state.toggle_mute();
        self.level();
    }
    fn level(&self) {
        if let Some(engine) = &self.engine {
            engine.level(self.state.volume() as f32)
        }
    }
    /// Pauses and lets the engine go, as leaving the channel unmounts the
    /// web's players. The file stays for the next play.
    pub fn stop(&mut self) {
        if self.state.playing {
            self.state.toggle(true);
        }
        self.engine = None;
        self.awaiting = false;
    }
    /// Whether the clip needs following: playing, loading, measuring or
    /// waiting for the picture at a new point.
    pub fn busy(&self) -> bool {
        self.state.playing || self.state.loading || self.measure.is_some() || self.awaiting
    }
    /// Whether it plays aloud. Unlike the state, which follows only a window
    /// that shows, this knows of the end at once.
    pub fn heard(&self) -> bool {
        self.state.playing
            && self.state.volume() > 0.
            && self.engine.as_ref().is_some_and(Engine::sounds)
    }
    fn apply(&mut self, step: Step, route: Option<Route>) {
        match step {
            Step::Stay | Step::Fetch => {}
            Step::Pause => {
                if let Some(engine) = &mut self.engine {
                    engine.pause(true);
                    self.state.advance(engine.position());
                }
            }
            Step::Play(at) => {
                let resumable = same_route(&self.route, &route)
                    && self
                        .engine
                        .as_ref()
                        .is_some_and(|e| (e.position() - at).abs() < 0.05);
                if resumable && let Some(engine) = &mut self.engine {
                    engine.pause(false)
                } else {
                    self.start(at, route, true)
                }
            }
            Step::Seek(at) => {
                if self.engine.is_some() || self.state.playing {
                    let playing = self.state.playing;
                    self.start(at, route, playing);
                }
            }
        }
    }
    fn start(&mut self, at: f64, route: Option<Route>, playing: bool) {
        self.engine = None;
        self.awaiting = false;
        self.route = route.clone();
        let Some(source) = self.source.clone() else {
            return;
        };
        let level = self.state.volume() as f32;
        let engine = match (source, route) {
            (Source::Video(file), route) => {
                clip::Player::start(file, at, route, level).map(|p| Engine::Video(Box::new(p)))
            }
            (Source::Sound(bytes), Some(route)) => {
                player::Feed::start(route, at, level, move |feed| {
                    player::decode(&bytes, at, feed)
                })
                .map(|feed| Engine::Sound(feed, None))
            }
            (Source::Coming(file), Some(route)) => {
                let halt = file.player();
                let file = halt.reading().clone();
                player::Feed::start(route, at, level, move |feed| {
                    player::follow(&file, at, feed)
                })
                .map(|feed| Engine::Sound(feed, Some(halt)))
            }
            (_, None) => {
                self.state.error();
                return;
            }
        };
        match engine {
            Ok(mut engine) => {
                if !playing {
                    engine.pause(true);
                }
                self.awaiting = matches!(engine, Engine::Video(_));
                self.engine = Some(engine);
            }
            Err(e) => self.failed(e),
        }
    }
    /// No more of the file came. It stays where it is, and what is here of
    /// the file stays too, unless the rest of it will never come.
    fn lost(&mut self) {
        self.state.fetch_failed();
        if self.source.as_ref().is_some_and(|source| !source.lasts()) {
            self.source = None;
        }
    }
    fn failed(&mut self, error: &str) {
        if error == clip::UNSUPPORTED {
            self.state.unsupported()
        } else {
            self.state.error()
        }
    }
    /// Follows the engine: where it is, the newest picture, the end or a
    /// failure, the measured waveform. A change of route moves the sound
    /// there from where it is; joining a call is none, as the shared mixer
    /// follows the call. True when anything shown changed.
    pub fn tick(&mut self, route: Option<Route>) -> bool {
        let mut changed = false;
        if let Some(job) = self.measure.take_if(|job| job.is_finished()) {
            if let Ok(Some(wave)) = job.join() {
                self.learn(wave);
            }
            changed = true;
        }
        self.measure();
        let Some(engine) = &mut self.engine else {
            return changed;
        };
        if let Engine::Video(video) = engine {
            if let Some(seconds) = video.duration()
                && (self.state.duration - seconds).abs() > 0.5
            {
                self.state.learn_duration(seconds);
                changed = true;
            }
            if let Some(picture) = video.picture() {
                self.picture = Some(picture);
                self.awaiting = false;
                changed = true;
            }
        }
        if self.state.playing {
            let at = engine.position();
            changed |= (at - self.state.position).abs() > 0.01;
            self.state.advance(at);
        }
        match engine.poll() {
            Some(Ok(())) => {
                self.engine = None;
                self.awaiting = false;
                self.state.ended();
                return true;
            }
            Some(Err(e)) => {
                let lost = engine.lost();
                self.engine = None;
                self.awaiting = false;
                if lost {
                    self.lost();
                } else {
                    self.failed(e);
                }
                return true;
            }
            None => {}
        }
        if self.state.playing && !same_route(&self.route, &route) {
            let at = self.state.position;
            self.start(at, route, true);
        }
        changed
    }
    /// A test's way to show a clip as if it had played.
    pub fn fixture(&mut self, picture: Option<Picture>, peaks: Option<Vec<f32>>) {
        self.picture = picture;
        self.peaks = peaks;
    }
}

/// Routes compared by where they lead.
fn same_route(a: &Option<Route>, b: &Option<Route>) -> bool {
    match (a, b) {
        (None, None) | (Some(Route::Tap), Some(Route::Tap)) => true,
        (Some(Route::Held(a)), Some(Route::Held(b))) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

#[cfg(test)]
pub(crate) mod tests;
