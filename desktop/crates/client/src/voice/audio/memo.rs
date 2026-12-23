//! Voice messages have independent local queues and no connection to the SFU.
//! Only a completed clip can be passed to the upload operation.
mod stream;
mod webm;
use super::{
    player::Feed,
    sound::{Each, Job, Pair},
    tap::{Kind, Tap},
    *,
};
use crate::{
    media::{layout, peaks::Meter},
    voice::Controller,
};
use ogg::{
    PacketReader,
    PacketWriteEndInfo::{EndPage, EndStream, NormalPacket},
    PacketWriter,
};
use std::{
    io::{Read, Seek},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use stream::Stream;

const INVALID: &str = "Nie można odtworzyć nagrania.";
/// The longest recording, in frames: ten minutes.
const LIMIT: u32 = 600 * 50;
/// The shortest, half a second.
const LEAST: u32 = 25;
const BYTES: usize = 16 * 1024 * 1024;

/// How often a recording says how loud it is, in frames: every 80 ms.
const LEVEL: u32 = 4;
/// Bars of a recording's picture.
pub const BARS: usize = 240;
/// The longest recording in seconds.
pub const SECONDS: f64 = LIMIT as f64 / 50.;

#[derive(Clone, PartialEq, Eq)]
pub struct Clip {
    bytes: Arc<Vec<u8>>,
    frames: u32,
}
impl std::fmt::Debug for Clip {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Clip")
            .field("frames", &self.frames)
            .finish_non_exhaustive()
    }
}
impl Clip {
    pub fn seconds(&self) -> f64 {
        self.frames as f64 / 50.
    }
    pub(crate) fn size(&self) -> u64 {
        self.bytes.len() as u64
    }
    pub(crate) fn upload(&self) -> ResultWire<Vec<u8>> {
        if self.frames == 0 || self.frames > LIMIT || self.bytes.len() > BYTES {
            return Err(INVALID);
        }
        Ok(self.bytes.as_ref().clone())
    }
    pub(crate) fn received(bytes: Vec<u8>) -> ResultWire<Self> {
        if bytes.len() > BYTES
            || !(bytes.starts_with(b"OggS") || bytes.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]))
        {
            return Err(INVALID);
        }
        Ok(Self {
            bytes: Arc::new(bytes),
            frames: 0,
        })
    }
}
struct Recorder {
    codec: opus::Encoder,
    writer: PacketWriter<'static, Vec<u8>>,
    frames: u32,
    skip: u16,
}
impl Recorder {
    fn new() -> ResultWire<Self> {
        let mut codec = opus::Encoder::new(48000, opus::Channels::Mono, opus::Application::Voip)
            .map_err(|_| DEVICE)?;
        codec
            .set_bitrate(opus::Bitrate::Bits(48000))
            .map_err(|_| DEVICE)?;
        let skip = codec.get_lookahead().map_err(|_| DEVICE)? as u16;
        let mut head = b"OpusHead\x01\x01".to_vec();
        head.extend(skip.to_le_bytes());
        head.extend(48000u32.to_le_bytes());
        head.extend([0; 3]);
        let mut writer = PacketWriter::new(Vec::new());
        writer
            .write_packet(head, 1, EndPage, 0)
            .map_err(|_| DEVICE)?;
        writer
            .write_packet(
                b"OpusTags\x08\0\0\0Stellarr\0\0\0\0".to_vec(),
                1,
                EndPage,
                0,
            )
            .map_err(|_| DEVICE)?;
        Ok(Self {
            codec,
            writer,
            frames: 0,
            skip,
        })
    }
    fn push(&mut self, frame: &[f32; N]) -> ResultWire<()> {
        if self.frames >= LIMIT || self.writer.inner().len() > BYTES {
            return Err(DEVICE);
        }
        let packet = self
            .codec
            .encode_vec_float(frame, 1275)
            .map_err(|_| DEVICE)?;
        self.frames += 1;
        let end = if self.frames.is_multiple_of(50) {
            EndPage
        } else {
            NormalPacket
        };
        self.writer
            .write_packet(packet, 1, end, u64::from(self.frames) * N as u64)
            .map_err(|_| DEVICE)
    }
    fn finish(mut self) -> ResultWire<Clip> {
        let flush = self
            .codec
            .encode_vec_float(&[0.; N], 1275)
            .map_err(|_| DEVICE)?;
        self.writer
            .write_packet(
                flush,
                1,
                EndStream,
                u64::from(self.frames) * N as u64 + u64::from(self.skip),
            )
            .map_err(|_| DEVICE)?;
        Ok(Clip {
            bytes: Arc::new(self.writer.into_inner()),
            frames: self.frames,
        })
    }
}

/// Why there is no recording.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// The microphone did not open.
    Closed,
    /// The microphone stopped while it was recorded.
    Broken,
    Short,
}
/// A finished recording and its bars.
#[derive(Debug)]
pub struct Take {
    pub clip: Clip,
    /// [BARS] levels up to 1, measured over the whole of it.
    pub peaks: Vec<f32>,
}
/// What the recording has said so far.
#[derive(Default)]
struct Heard {
    open: bool,
    frames: u32,
    /// Loudness since the last look, oldest first.
    levels: Vec<f32>,
}
/// How loud the end of a frame is, from the web's 0.08 of silence to 1:
/// its analyser holds 256 samples.
fn level(frame: &[f32; N]) -> f32 {
    let last = &frame[N - 256..];
    let energy: f32 = last.iter().map(|x| x * x).sum();
    ((energy / last.len() as f32).sqrt() * 5.5).clamp(0.08, 1.)
}

pub struct Recording {
    cancel: Flag,
    finish: Flag,
    heard: Arc<Mutex<Heard>>,
    job: Option<JoinHandle<Result<Take, Fault>>>,
}
impl Drop for Recording {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}
impl Recording {
    pub fn stop(&self) {
        self.finish.store(true, Ordering::Release);
    }
    /// Whether the microphone is open.
    pub fn open(&self) -> bool {
        self.heard.lock().unwrap().open
    }
    /// Seconds recorded.
    pub fn elapsed(&self) -> f64 {
        f64::from(self.heard.lock().unwrap().frames) / 50.
    }
    /// The levels heard since the last call, oldest first.
    pub fn levels(&self) -> Vec<f32> {
        std::mem::take(&mut self.heard.lock().unwrap().levels)
    }
    pub fn poll(&mut self) -> Option<Result<Take, Fault>> {
        if !self.job.as_ref()?.is_finished() {
            return None;
        }
        Some(self.job.take()?.join().unwrap_or(Err(Fault::Broken)))
    }
}
impl Controller {
    /// Records from the chosen microphone, beside a call too.
    pub fn record(&self) -> Result<Recording, Fault> {
        if self.tx.is_closed() {
            return Err(Fault::Closed);
        }
        let cancel = Flag::default();
        let finish = Flag::default();
        let heard = Arc::<Mutex<Heard>>::default();
        let aborted = cancel.clone();
        let stop = finish.clone();
        let tell = heard.clone();
        let routes = self.routes.clone();
        let job = thread::Builder::new()
            .name("voice-message".into())
            .spawn(move || {
                let samples = queue();
                let failed = Flag::default();
                let mut writer = Recorder::new().map_err(|_| Fault::Closed)?;
                let mut meter = Meter::default();
                // Processed as in voice activity, as the web processes a
                // recording: push to talk belongs to calls, and its gate
                // would stay shut with no key to open it.
                let mut processor = processing::Capture::new(routes.tuning, false);
                if aborted.load(Ordering::Acquire) || stop.load(Ordering::Acquire) {
                    return Err(Fault::Short);
                }
                let chosen = routes.selected[0].as_deref();
                let stream =
                    start(chosen, samples.clone(), failed.clone()).map_err(|_| Fault::Closed)?;
                tell.lock().unwrap().open = true;
                #[cfg(target_os = "macos")]
                let _exact = crate::voice::timers::Exact::keep();
                let started = Instant::now();
                let mut last = Instant::now();
                while !stop.load(Ordering::Acquire)
                    && writer.frames < LIMIT
                    && started.elapsed() < Duration::from_secs(600)
                {
                    if aborted.load(Ordering::Acquire)
                        || failed.load(Ordering::Acquire)
                        || last.elapsed() > Duration::from_secs(3)
                    {
                        return Err(Fault::Broken);
                    }
                    let mut q = samples.lock().unwrap();
                    if q.len() < N {
                        drop(q);
                        thread::sleep(Duration::from_millis(5));
                        continue;
                    }
                    let mut frame = [0.; N];
                    for (s, x) in frame.iter_mut().zip(q.drain(..N)) {
                        *s = x;
                    }
                    drop(q);
                    processor
                        .process(&mut frame, None)
                        .map_err(|_| Fault::Broken)?;
                    writer.push(&frame).map_err(|_| Fault::Broken)?;
                    meter.push(&frame);
                    last = Instant::now();
                    let mut heard = tell.lock().unwrap();
                    heard.frames = writer.frames;
                    if writer.frames.is_multiple_of(LEVEL) {
                        heard.levels.push(level(&frame))
                    }
                }
                drop(stream);
                if writer.frames < LEAST {
                    return Err(Fault::Short);
                }
                Ok(Take {
                    clip: writer.finish().map_err(|_| Fault::Broken)?,
                    peaks: meter.peaks(BARS),
                })
            })
            .map_err(|_| Fault::Closed)?;
        Ok(Recording {
            cancel,
            finish,
            heard,
            job: Some(job),
        })
    }
}
/// Opus in Ogg or WebM, at 48 kHz. Anything else is an error before the
/// first block.
pub(super) fn decode(job: &mut Job) -> ResultWire<()> {
    let mut source = job.source();
    let head = layout::begins(&mut source).map_err(|_| INVALID)?;
    let webm = head == layout::webm::EBML.to_be_bytes();
    if !webm && head != *b"OggS" {
        return Err(INVALID);
    }
    let size = job.bytes.size();
    let file = job.laid(source)?;
    // How far the sound had come where the rest of the file goes on.
    let gone = (job.begins * 48_000.).round() as usize;
    let each: Each = &mut |pairs, hz| job.give(pairs, hz);
    if webm {
        webm::decode(file, size, each)
    } else {
        ogg(file, gone, each)
    }
}
fn ogg(file: impl Read + Seek, gone: usize, each: Each) -> ResultWire<()> {
    let mut reader = PacketReader::new(file);
    let mut next = || reader.read_packet().map_err(|_| INVALID)?.ok_or(INVALID);
    let head = next()?;
    let mut stream = Stream::open(&head.data)?;
    let start = gone + stream.skip;
    let tags = next()?;
    if !tags.data.starts_with(b"OpusTags") || tags.stream_serial() != head.stream_serial() {
        return Err(INVALID);
    }
    let mut sample = gone;
    loop {
        let p = next()?;
        if p.stream_serial() != head.stream_serial() || p.data.is_empty() || p.data.len() > 8192 {
            return Err(INVALID);
        }
        let frames = stream.decode(&p.data)?;
        let n = frames.len();
        let end = if p.last_in_stream() {
            usize::try_from(p.absgp_page()).map_err(|_| INVALID)?
        } else {
            sample + n
        };
        if end < sample || end > sample + n {
            return Err(INVALID);
        }
        if end > start {
            each(&frames[start.saturating_sub(sample)..end - sample], 48_000)?
        }
        sample = end;
        if p.last_in_stream() {
            return if sample > start { Ok(()) } else { Err(INVALID) };
        }
    }
}
pub struct Playback {
    /// Plays through a tap, as messages' sounds do. None in the call's own
    /// mixer.
    feed: Option<Feed>,
}
impl std::fmt::Debug for Playback {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Playback")
    }
}
impl Playback {
    /// Nothing of its own: the sound plays elsewhere.
    fn silent() -> Self {
        Self { feed: None }
    }
    /// What `produce` gives, left and right, through a tap.
    fn through(
        tap: Tap,
        gain: f32,
        produce: impl FnOnce(&mut dyn FnMut(&[Pair]) -> ResultWire<()>) -> ResultWire<()>
        + Send
        + 'static,
    ) -> ResultWire<Self> {
        Ok(Self {
            feed: Some(Feed::through(tap, 0., gain, produce)?),
        })
    }
    /// Seconds into the clip.
    pub fn position(&self) -> f64 {
        self.feed.as_ref().map_or(0., Feed::position)
    }
    pub fn poll(&mut self) -> Option<ResultWire<()>> {
        self.feed.as_mut()?.poll()
    }
}
/// Where an alert plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::voice) enum AlertRoute {
    /// The call's mixer, with the call's own sounds.
    Call,
    /// A tap: the chosen speaker, or the mix of a call that is up.
    Tap,
}
impl Controller {
    /// The web's message sound, or with `ring` its incoming-call ring over
    /// and over. As the web's `systemFx` they play at the clip's own level,
    /// whatever the voice volume, deafening or a call. Dropping the Playback
    /// stops one that plays through a tap, also during a silent gap.
    pub fn alert(&mut self, ring: bool) -> ResultWire<Playback> {
        match self.alert_route(ring) {
            AlertRoute::Call => {
                self.sound(crate::voice::Fx::Notification);
                self.send();
                Ok(Playback::silent())
            }
            AlertRoute::Tap if ring => self.play_pairs(1., |feed| {
                loop {
                    feed(crate::voice::fx::ring())?
                }
            }),
            AlertRoute::Tap => {
                self.play_pairs(1., |feed| feed(crate::voice::Fx::Notification.samples()))
            }
        }
    }
    /// In a connected call the message sound joins the call's own sounds,
    /// so the chosen speaker plays it and echo cancellation hears it. The
    /// ring loops through a tap of its own, as does anything outside a call
    /// or while one is still joining, when a queued sound would come late.
    pub(in crate::voice) fn alert_route(&self, ring: bool) -> AlertRoute {
        if !ring && self.connected {
            AlertRoute::Call
        } else {
            AlertRoute::Tap
        }
    }
    /// Plays a recording from `from` seconds on, into the call while one is
    /// up.
    pub fn play_clip(&self, clip: Clip, from: f64) -> ResultWire<Playback> {
        if self.tx.is_closed() {
            return Err(DEVICE);
        }
        let gain = self.routes.tuning.output_volume as f32 / 100.;
        let feed = Feed::start(player::Route::Tap, from, gain, move |feed| {
            player::decode(&clip.bytes, from, feed)
        })?;
        Ok(Playback { feed: Some(feed) })
    }
    /// A room sound outside a call, left and right on the speaker that
    /// plays messages' sounds, at the soundboard's level alone as in one.
    pub(in crate::voice) fn play_sound(
        &self,
        pcm: crate::voice::board::Pcm,
        level: u8,
    ) -> ResultWire<Playback> {
        if self.current.is_some() {
            return Err(DEVICE);
        }
        self.play_beside(pcm, level)
    }
    /// The same in a call as well, which mixes it into its own.
    pub(in crate::voice) fn play_beside(
        &self,
        pcm: crate::voice::board::Pcm,
        level: u8,
    ) -> ResultWire<Playback> {
        self.play_pairs(f32::from(level) / 100., move |feed| feed(&pcm.0))
    }
    /// A call sound while no call is up, at its own level like the web's clips.
    pub(in crate::voice) fn play_fx(&self, fx: crate::voice::Fx) -> ResultWire<Playback> {
        if self.connected {
            return Err(DEVICE);
        }
        self.play_pairs(1., move |feed| feed(fx.samples()))
    }
    /// Plays left and right on the chosen speaker, or in the mix of a call
    /// that is up or joined meanwhile. A detached controller opens no device.
    fn play_pairs(
        &self,
        gain: f32,
        produce: impl FnOnce(&mut dyn FnMut(&[Pair]) -> ResultWire<()>) -> ResultWire<()>
        + Send
        + 'static,
    ) -> ResultWire<Playback> {
        if self.tx.is_closed() {
            return Err(DEVICE);
        }
        #[cfg(test)]
        if super::stand_in::installed() {
            return Ok(Playback::silent());
        }
        Playback::through(Tap::open(Kind::Media), gain, produce)
    }
}
#[test]
fn an_audition_carries_on_into_a_call_joined_meanwhile() {
    use crate::voice::{board::Pcm, devices::Routes, fx};
    let taps = super::tap::Taps::testing();
    // A second in which every sample is a value of its own.
    let clip: Vec<Pair> = (1..=N * 50)
        .map(|i| [i as f32 * 1e-5, i as f32 * -5e-6])
        .collect();
    let pcm = Pcm(clip.clone().into());
    let tap = taps.open(Kind::Media);
    let mut audition = Playback::through(tap, 0.5, move |feed| feed(&pcm.0)).unwrap();
    let mut speaker = taps.speaker();
    let played = speaker.playback();
    // The call's own volume leaves the audition alone.
    let mut mixer = Mixer::new().unwrap();
    let mut routes = Routes::default();
    routes.tuning.output_volume = 30;
    mixer.configure(&routes).unwrap();
    let mut call: Option<fx::Player> = None;
    let (mut before, mut during) = (Vec::new(), Vec::new());
    let started = Instant::now();
    let done = loop {
        assert!(started.elapsed() < Duration::from_secs(10), "no end");
        // The call is joined once some of the clip was heard outside it. Its
        // queue holds a tenth of the clip, so the most is still to come.
        if call.is_none() && before.iter().any(|pair| *pair != [0.; 2]) {
            let mut sounds = fx::Player::on(taps);
            sounds.take_taps();
            call = Some(sounds);
        }
        let now = Instant::now();
        speaker.step(now);
        before.extend(played.lock().unwrap().drain(..));
        if let Some(sounds) = &mut call {
            let board = &mut Default::default();
            during.extend(mixer.frame(board, Some(sounds), now, now, &mut |_| {}));
        }
        if let Some(done) = audition.poll() {
            break done;
        }
        thread::sleep(Duration::from_millis(2));
    };
    assert_eq!(done, Ok(()));
    for heard in [&mut before, &mut during] {
        heard.retain(|pair| *pair != [0.; 2]);
        assert!(!heard.is_empty(), "heard outside the call and in it");
    }
    let whole: Vec<Pair> = clip.iter().map(|pair| pair.map(|x| x * 0.5)).collect();
    assert_eq!([before, during].concat(), whole, "whole and in order");
}

#[test]
fn a_sound_that_ended_closes_the_speaker_while_still_held() {
    let taps = super::tap::Taps::testing();
    let sound = crate::voice::Fx::Leave.samples();
    let tap = taps.open(Kind::Media);
    let _held = Playback::through(tap, 1., |feed| feed(sound)).unwrap();
    let mut speaker = taps.speaker();
    let played = speaker.playback();
    let started = Instant::now();
    let mut heard = 0;
    // As the app's speaker looks, until it closes by itself.
    while speaker.step(Instant::now()) {
        assert!(started.elapsed() < Duration::from_secs(10), "it stays open");
        heard += played.lock().unwrap().drain(..).count();
        thread::sleep(Duration::from_millis(2));
    }
    assert!(heard >= sound.len());
    assert_eq!(taps.count(), 0);
}

#[test]
fn a_ring_let_go_of_leaves_the_speaker() {
    let taps = super::tap::Taps::testing();
    let ring = Playback::through(taps.open(Kind::Media), 1., |feed| {
        loop {
            feed(crate::voice::fx::ring())?
        }
    });
    assert_eq!(taps.count(), 1);
    drop(ring);
    let dropped = Instant::now();
    while taps.count() > 0 {
        assert!(dropped.elapsed() < Duration::from_secs(5), "it rings on");
        thread::sleep(Duration::from_millis(1));
    }
}

/// A recording of `seconds`, in each of which another tone sounds: 400 Hz in
/// the first and 20 more in every next one.
#[cfg(test)]
pub(crate) fn scale(seconds: usize) -> Vec<u8> {
    let mut recorder = Recorder::new().unwrap();
    for i in 0..seconds * 50 {
        let hz = (400 + 20 * (i / 50)) as f64;
        let mut frame = [0.; N];
        for (n, x) in frame.iter_mut().enumerate() {
            let t = (i % 50 * N + n) as f64 / 48_000.;
            *x = (0.3 * (std::f64::consts::TAU * hz * t).sin()) as f32;
        }
        recorder.push(&frame).unwrap();
    }
    recorder.finish().unwrap().bytes.to_vec()
}

/// An Ogg's head and its packets.
#[cfg(test)]
pub(crate) fn packets(ogg: &[u8]) -> (Vec<u8>, Vec<Vec<u8>>) {
    let mut reader = PacketReader::new(std::io::Cursor::new(ogg));
    let mut next = || reader.read_packet().unwrap().map(|p| p.data);
    let head = next().unwrap();
    next();
    (head, std::iter::from_fn(next).collect())
}

#[test]
fn silent_memo_trims_encoder_delay_and_matches_duration() {
    let mut r = Recorder::new().unwrap();
    for _ in 0..55 {
        r.push(&[0.; N]).unwrap();
    }
    let clip = r.finish().unwrap();
    assert_eq!(clip.seconds(), 1.1);
    let decode =
        |bytes: &[u8], each: Each| super::sound::decode(super::sound::Bytes::Here(bytes), 0., each);
    let mut count = 0;
    decode(&clip.upload().unwrap(), &mut |pcm, _| {
        assert!(pcm.as_flattened().iter().all(|x| x.abs() < 0.01));
        count += pcm.len();
        Ok(())
    })
    .unwrap();
    assert_eq!(count, N * 55);
    assert!(
        Clip::received(clip.upload().unwrap())
            .unwrap()
            .upload()
            .is_err()
    );
    assert!(decode(&clip.bytes[..80], &mut |_, _| Ok(())).is_err());
}

#[test]
fn a_level_is_the_loudness_of_the_last_samples() {
    // Silence keeps the web's least level, and what came before the last
    // 256 samples is not counted.
    assert_eq!(level(&[0.; N]), 0.08);
    let mut frame = [1.; N];
    frame[N - 256..].fill(0.1);
    assert!((level(&frame) - 0.55).abs() < 1e-3);
    assert_eq!(level(&[0.5; N]), 1.);
}

#[cfg(feature = "fixtures")]
pub fn synthetic_voice_message() -> Clip {
    synthetic_take(1.).clip
}
/// `seconds` of a hum that swells and fades.
#[cfg(feature = "fixtures")]
fn synthetic_take(seconds: f64) -> Take {
    let mut recorder = Recorder::new().unwrap();
    let mut meter = Meter::default();
    for i in 0..(seconds * 50.).ceil() as usize {
        let loud = 0.05 + 0.2 * (i as f32 * 0.19).sin().abs();
        let mut frame = [0.; N];
        for (n, x) in frame.iter_mut().enumerate() {
            *x = loud * (n as f32 * std::f32::consts::TAU / 240.).sin();
        }
        recorder.push(&frame).unwrap();
        meter.push(&frame);
    }
    Take {
        clip: recorder.finish().unwrap(),
        peaks: meter.peaks(BARS),
    }
}
/// A recording that opened no device: `seconds` in, with the `levels` heard
/// so far. Stopped, it hands over a take of that length, or `fault`.
#[cfg(feature = "fixtures")]
pub fn synthetic_recording(seconds: f64, levels: Vec<f32>, fault: Option<Fault>) -> Recording {
    let cancel = Flag::default();
    let finish = Flag::default();
    let (aborted, stop) = (cancel.clone(), finish.clone());
    let job = thread::spawn(move || {
        while !stop.load(Ordering::Acquire) && !aborted.load(Ordering::Acquire) {
            thread::sleep(Duration::from_millis(1));
        }
        fault.map_or_else(|| Ok(synthetic_take(seconds)), Err)
    });
    let heard = Heard {
        open: true,
        frames: (seconds * 50.) as u32,
        levels,
    };
    Recording {
        cancel,
        finish,
        heard: Arc::new(Mutex::new(heard)),
        job: Some(job),
    }
}
