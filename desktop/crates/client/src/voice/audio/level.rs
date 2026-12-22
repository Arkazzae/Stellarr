//! How loud the microphone is, for an activity the person let hear it. The
//! web opens a microphone of the browser's own for it and reads its newest
//! samples twenty times a second (sdk/host/devices.js). Here a call lends the
//! level of the microphone it has, taken where the browser would hand over
//! the track: after the echo canceller and the built-in suppressor, before
//! the input gain and the gate. Outside a call the chosen microphone opens
//! for the level alone. The sound itself never leaves this module.
use super::*;
use crate::voice::{Controller, talk::Talk};

/// How many of the newest samples a reading looks at, as the web's analyser.
const WINDOW: usize = 512;
/// A level this old is no longer what the microphone hears.
const STALE: Duration = Duration::from_millis(250);
/// How often the level's own microphone is looked at.
const POLL: Duration = Duration::from_millis(5);

/// The level of the newest samples, 0 to 1, by the web's measure.
pub(super) fn loudness(samples: &[f32]) -> f32 {
    let newest = &samples[samples.len().saturating_sub(WINDOW)..];
    if newest.is_empty() {
        return 0.;
    }
    let mean = newest.iter().map(|x| x * x).sum::<f32>() / newest.len() as f32;
    (mean.sqrt() * 2.).min(1.)
}

/// What a meter says now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reading {
    /// The microphone is being opened.
    Waiting,
    Level(f32),
    /// It did not open, or went away.
    Lost,
}
/// The microphone's level, written where the sound is and read by whoever
/// passes it on.
#[derive(Debug, Default)]
pub struct Meter(Mutex<State>);
#[derive(Debug, Default)]
struct State {
    open: bool,
    lost: bool,
    muted: bool,
    heard: Option<(f32, Instant)>,
}
impl Meter {
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn read(&self) -> Reading {
        let s = self.state();
        if s.lost {
            return Reading::Lost;
        }
        if !s.open {
            return Reading::Waiting;
        }
        let heard = s.heard.filter(|(_, at)| !s.muted && at.elapsed() < STALE);
        Reading::Level(heard.map_or(0., |(level, _)| level))
    }
    pub fn hear(&self, level: f32) {
        self.state().heard = Some((level, Instant::now()));
    }
    /// The microphone is there, whether or not it is heard yet.
    pub fn open(&self) {
        self.state().open = true;
    }
    pub fn lose(&self) {
        self.state().lost = true;
    }
    fn mute(&self, muted: bool) {
        self.state().muted = muted;
    }
}

/// A microphone open for the level alone, until this is dropped.
#[derive(Debug)]
pub(in crate::voice) struct Gauge {
    stop: Flag,
    /// The microphone it was asked for.
    input: Option<String>,
}
impl Drop for Gauge {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}
impl Gauge {
    fn start(input: Option<String>, meter: Arc<Meter>) -> Self {
        let stop = Flag::default();
        let gauge = Self {
            stop: stop.clone(),
            input: input.clone(),
        };
        let told = meter.clone();
        let job = std::thread::Builder::new()
            .name("activity-level".into())
            .spawn(move || {
                if measure(input.as_deref(), &meter, &stop).is_err() {
                    meter.lose()
                }
            });
        if job.is_err() {
            told.lose()
        }
        gauge
    }
}
/// Feeds the meter from a microphone until told to stop. A chosen one that
/// is not there gives way to the system's, as in a call.
fn measure(input: Option<&str>, meter: &Meter, stop: &Flag) -> ResultWire<()> {
    if stop.load(Ordering::Acquire) {
        return Ok(());
    }
    let (samples, failed) = (queue(), Flag::default());
    let open = |name| start(name, true, samples.clone(), failed.clone());
    let _stream = match input {
        Some(name) => open(Some(name)).or_else(|_| open(None)),
        None => open(None),
    }?;
    meter.open();
    // The browser's own processing, as far as it changes how loud a voice
    // is: with nothing played there is no echo to take out.
    let mut chain = processing::Capture::new(
        Tuning {
            echo_cancellation: false,
            auto_gain_control: false,
            input_gate: false,
            ..Tuning::default()
        },
        false,
    );
    let mut frame = [0.; N];
    while !stop.load(Ordering::Acquire) {
        if failed.load(Ordering::Acquire) {
            return Err(DEVICE);
        }
        loop {
            {
                let mut q = samples.lock().unwrap_or_else(|e| e.into_inner());
                if q.len() < N {
                    break;
                }
                for (to, from) in frame.iter_mut().zip(q.drain(..N)) {
                    *to = from;
                }
            }
            chain.process(&mut frame, None).map_err(|_| DEVICE)?;
            meter.hear(chain.level());
        }
        std::thread::sleep(POLL);
    }
    Ok(())
}

impl Controller {
    /// The microphone's level while an activity is `wanted` to have it, for
    /// as long as this is asked. In a call it is the call's microphone,
    /// silent while the call has you muted; joining or leaving one changes
    /// where it comes from, not the meter.
    pub fn activity_level(&mut self, wanted: bool) -> Option<Arc<Meter>> {
        if !wanted {
            self.gauge = None;
            if self.meter.take().is_some() {
                self.send();
            }
            return None;
        }
        if self.meter.is_none() {
            self.meter = Some(Arc::default());
            self.send();
        }
        let meter = self.meter.clone()?;
        let input = &self.routes.selected[0];
        // A detached controller has no hardware: a test feeds its meter.
        if self.current.is_some() || self.tx.is_closed() {
            self.gauge = None;
            meter.open();
        } else if self.gauge.as_ref().is_none_or(|g| g.input != *input) {
            self.gauge = None;
            self.gauge = Some(Gauge::start(input.clone(), meter.clone()));
        }
        Some(meter)
    }
    /// The meter follows the mute the others are told of, as the web's does.
    pub(in crate::voice) fn mute_level(&self, target: Option<&crate::voice::Target>) {
        if let Some(meter) = &self.meter {
            meter.mute(target.is_some_and(Talk::signalled))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voice::{Channel, Update, fresh_controller};

    #[test]
    fn a_level_is_the_webs_measure_of_the_newest_samples() {
        assert_eq!(loudness(&[]), 0.);
        assert_eq!(loudness(&[0.; N]), 0.);
        // A steady half is at 0.5 root mean square, which the web doubles.
        assert_eq!(loudness(&[0.5; N]), 1.);
        assert!((loudness(&[0.1; N]) - 0.2).abs() < 1e-6);
        // Only the newest 512 samples count.
        let mut frame = [0.9; N];
        frame[N - WINDOW..].fill(0.);
        assert_eq!(loudness(&frame), 0.);
        assert_eq!(loudness(&[1.; 10]), 1.);
    }
    #[test]
    fn a_meter_waits_reads_goes_stale_and_is_lost_for_good() {
        let m = Meter::default();
        m.hear(0.4);
        assert_eq!(m.read(), Reading::Waiting);
        m.open();
        assert_eq!(m.read(), Reading::Level(0.4));
        m.mute(true);
        assert_eq!(m.read(), Reading::Level(0.));
        m.mute(false);
        m.state().heard = Instant::now()
            .checked_sub(STALE * 2)
            .map(|then| (0.4, then));
        assert_eq!(m.read(), Reading::Level(0.));
        m.lose();
        m.hear(0.4);
        assert_eq!(m.read(), Reading::Lost);
    }
    #[test]
    fn the_level_follows_the_calls_mute_and_push_to_talk() {
        let (mut v, rx) = fresh_controller(
            vec![Channel {
                id: "1".into(),
                name: "r".into(),
            }],
            HashMap::new(),
        );
        v.select(Some(0));
        assert!(rx.borrow().as_ref().unwrap().meter.is_none());
        let meter = v.activity_level(true).unwrap();
        // The call's loop has the same meter, and no other microphone opens.
        let held = rx.borrow().as_ref().unwrap().meter.clone().unwrap();
        assert!(Arc::ptr_eq(&held, &meter) && v.gauge.is_none());
        assert!(Arc::ptr_eq(&v.activity_level(true).unwrap(), &meter));
        let level = |m: &Meter| {
            m.hear(0.3);
            m.read()
        };
        v.update(Update::Connected(1));
        assert_eq!(level(&meter), Reading::Level(0.));
        v.mute();
        assert_eq!(level(&meter), Reading::Level(0.3));
        // Deafening leaves the microphone as it is.
        v.deafen();
        assert_eq!(level(&meter), Reading::Level(0.3));
        v.deafen();
        // Once the key opened the microphone it is heard between presses,
        // as the web's, which mutes nothing per press.
        v.toggle_talk_mode();
        assert_eq!(level(&meter), Reading::Level(0.));
        v.talk(true);
        v.talk(false);
        assert_eq!(level(&meter), Reading::Level(0.3));
        // The call's microphone went and nothing took its place.
        v.update(Update::Device(
            1,
            crate::voice::DeviceKind::Microphone,
            Fallback::Unavailable,
        ));
        assert_eq!(meter.read(), Reading::Lost);
        assert!(v.activity_level(false).is_none());
        assert!(rx.borrow().as_ref().unwrap().meter.is_none());
    }
}
