//! The controls' state, as the web's `useMediaPlayback`: the engine owns
//! playback and the controls follow what it reports. A press changes the
//! state and says what the engine is to do next. Nothing here opens a file
//! or a device, so it runs anywhere.

/// What the engine is to do after a press.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Step {
    /// Nothing.
    Stay,
    /// Fetch the file; it plays when it arrives, as the web's deferred
    /// originals do.
    Fetch,
    /// Play from this point.
    Play(f64),
    Pause,
    /// Go to this point, playing or paused as before.
    Seek(f64),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Playback {
    pub playing: bool,
    /// Seconds from the start.
    pub position: f64,
    /// Seconds. Zero while unknown, which leaves seeking off as on the web.
    pub duration: f64,
    volume: f64,
    muted: bool,
    /// This file cannot be played here. The web disables its play button
    /// and names the file as one it cannot play.
    pub failed: bool,
    /// It failed because no FFmpeg here decodes its format, such as HEVC
    /// without a system FFmpeg that reads it: offered as a file to watch
    /// elsewhere.
    pub unsupported: bool,
    /// Play was pressed and the file is on its way.
    pub loading: bool,
    /// The last fetch failed, or broke off while it played. Play stays
    /// available for another attempt.
    pub fetch_failed: bool,
}

impl Default for Playback {
    fn default() -> Self {
        Self {
            playing: false,
            position: 0.,
            duration: 0.,
            volume: 1.,
            muted: false,
            failed: false,
            unsupported: false,
            loading: false,
            fetch_failed: false,
        }
    }
}

impl Playback {
    /// A player for a file whose length the uploader measured, if it did.
    pub fn new(duration: Option<f64>) -> Self {
        let mut state = Self::default();
        if let Some(seconds) = duration {
            state.learn_duration(seconds)
        }
        state
    }
    /// The level the engine plays at: nothing while muted.
    pub fn volume(&self) -> f64 {
        if self.muted { 0. } else { self.volume }
    }
    /// Play or pause. `fetched` says whether the file is here.
    pub fn toggle(&mut self, fetched: bool) -> Step {
        if self.failed || self.loading {
            return Step::Stay;
        }
        if self.playing {
            self.playing = false;
            return Step::Pause;
        }
        if !fetched {
            self.loading = true;
            self.fetch_failed = false;
            return Step::Fetch;
        }
        self.playing = true;
        self.fetch_failed = false;
        Step::Play(self.position)
    }
    /// The file arrived after a press of play, so it plays.
    pub fn arrived(&mut self) -> Step {
        self.loading = false;
        self.playing = true;
        Step::Play(self.position)
    }
    pub fn fetch_failed(&mut self) {
        self.playing = false;
        self.loading = false;
        self.fetch_failed = true;
    }
    /// Seeking needs a known length; the point is kept within it.
    pub fn seek(&mut self, seconds: f64) -> Step {
        if self.duration <= 0. || self.failed || !seconds.is_finite() {
            return Step::Stay;
        }
        self.position = seconds.clamp(0., self.duration);
        Step::Seek(self.position)
    }
    /// The engine says where it is.
    pub fn advance(&mut self, at: f64) {
        if at.is_finite() {
            self.position = if self.duration > 0. {
                at.clamp(0., self.duration)
            } else {
                at.max(0.)
            };
        }
    }
    /// The end of the file: stopped and back at the start, as the web's
    /// `ended` handler leaves it.
    pub fn ended(&mut self) {
        self.playing = false;
        self.position = 0.;
    }
    pub fn error(&mut self) {
        self.playing = false;
        self.loading = false;
        self.failed = true;
    }
    /// A failure for want of a decoder rather than a broken file.
    pub fn unsupported(&mut self) {
        self.error();
        self.unsupported = true;
    }
    pub fn learn_duration(&mut self, seconds: f64) {
        if seconds.is_finite() && seconds > 0. {
            self.duration = seconds
        }
    }
    /// A new level unmutes, as setting the element's volume does.
    pub fn change_volume(&mut self, level: f64) {
        if level.is_finite() {
            self.volume = level.clamp(0., 1.);
            self.muted = false;
        }
    }
    /// At level zero the button restores full volume; otherwise it mutes
    /// and unmutes, and the slider keeps the level to come back to.
    pub fn toggle_mute(&mut self) {
        if self.volume == 0. {
            self.change_volume(1.)
        } else {
            self.muted = !self.muted
        }
    }
    /// How much has played, 0 to 1.
    pub fn progress(&self) -> f64 {
        if self.duration > 0. {
            (self.position / self.duration).clamp(0., 1.)
        } else {
            0.
        }
    }
    /// Whether a point can be chosen now.
    pub fn seekable(&self) -> bool {
        !self.failed && self.duration > 0.
    }
}

/// Seconds as "m:ss"; anything that is not a usable time reads "0:00".
pub fn clock(seconds: f64) -> String {
    if !seconds.is_finite() || seconds < 0. {
        return "0:00".into();
    }
    let whole = seconds.floor() as u64;
    format!("{}:{:02}", whole / 60, whole % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn play_fetches_first_then_plays_pauses_and_resumes_in_place() {
        let mut p = Playback::new(Some(19.));
        assert_eq!(p.toggle(false), Step::Fetch);
        assert!(p.loading && !p.playing);
        assert_eq!(p.toggle(false), Step::Stay, "one fetch at a time");
        assert_eq!(p.arrived(), Step::Play(0.));
        assert!(p.playing && !p.loading);
        p.advance(4.2);
        assert_eq!(p.toggle(true), Step::Pause);
        assert!(!p.playing);
        assert_eq!(p.toggle(true), Step::Play(4.2));
    }

    #[test]
    fn seeking_needs_a_length_and_stays_inside_it() {
        let mut p = Playback::new(None);
        assert_eq!(p.seek(3.), Step::Stay);
        p.learn_duration(f64::NAN);
        assert_eq!(p.seek(3.), Step::Stay);
        p.learn_duration(10.);
        assert_eq!(p.seek(30.), Step::Seek(10.));
        assert_eq!(p.seek(-1.), Step::Seek(0.));
        assert_eq!(p.seek(2.5), Step::Seek(2.5));
        assert_eq!(p.progress(), 0.25);
        assert_eq!(p.seek(f64::INFINITY), Step::Stay);
    }

    #[test]
    fn the_end_rewinds_and_an_error_disables_play() {
        let mut p = Playback::new(Some(5.));
        p.toggle(false);
        p.arrived();
        p.advance(5.);
        p.ended();
        assert_eq!((p.playing, p.position), (false, 0.));
        assert_eq!(p.toggle(true), Step::Play(0.));
        p.error();
        assert!(p.failed && !p.playing && !p.unsupported);
        assert_eq!(p.toggle(true), Step::Stay);
        assert_eq!(p.seek(1.), Step::Stay);
        assert!(!p.seekable());
        let mut p = Playback::new(None);
        p.toggle(false);
        p.arrived();
        p.unsupported();
        assert!(p.failed && p.unsupported && !p.playing);
        assert_eq!(p.toggle(true), Step::Stay);
    }

    #[test]
    fn a_failed_fetch_can_be_tried_again() {
        let mut p = Playback::new(None);
        p.toggle(false);
        p.fetch_failed();
        assert!(p.fetch_failed && !p.loading && !p.failed);
        assert_eq!(p.toggle(false), Step::Fetch);
        assert!(!p.fetch_failed);
    }

    #[test]
    fn volume_mutes_restores_and_unmutes_on_change() {
        let mut p = Playback::default();
        p.change_volume(0.4);
        p.toggle_mute();
        assert_eq!(p.volume(), 0.);
        p.toggle_mute();
        assert_eq!(p.volume(), 0.4, "unmuting restores the level");
        p.toggle_mute();
        p.change_volume(0.7);
        assert_eq!(p.volume(), 0.7, "a new level unmutes");
        p.change_volume(0.);
        p.toggle_mute();
        assert_eq!(p.volume(), 1., "at zero the button restores full volume");
        p.change_volume(4.);
        assert_eq!(p.volume(), 1.);
    }

    #[test]
    fn times_read_as_minutes_and_seconds() {
        assert_eq!(clock(0.), "0:00");
        assert_eq!(clock(19.9), "0:19");
        assert_eq!(clock(61.), "1:01");
        assert_eq!(clock(3600.), "60:00");
        assert_eq!(clock(f64::NAN), "0:00");
        assert_eq!(clock(-2.), "0:00");
    }
}
