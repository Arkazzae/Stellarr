//! Voice messages have independent local queues and no connection to the SFU.
//! Only a completed clip can be passed to the upload operation.
mod stream;
mod webm;
use super::{
    player::Feed,
    sound::{Each, Pair},
    tap::{Kind, Tap},
    *,
};
use crate::voice::Controller;
use ogg::{
    PacketReader,
    PacketWriteEndInfo::{EndPage, EndStream, NormalPacket},
    PacketWriter,
};
use std::{
    io::Cursor,
    sync::atomic::AtomicU32,
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use stream::Stream;

const INVALID: &str = "Nie można odtworzyć nagrania.";
const SHORT: &str = "Nagranie jest za krótkie.";
const LIMIT: u32 = 600 * 50;
const BYTES: usize = 16 * 1024 * 1024;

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
        if self.frames < 5 {
            return Err(SHORT);
        }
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

pub struct Recording {
    cancel: Flag,
    finish: Flag,
    frames: Arc<AtomicU32>,
    job: Option<JoinHandle<ResultWire<Clip>>>,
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
    pub fn elapsed(&self) -> u32 {
        self.frames.load(Ordering::Acquire) / 50
    }
    pub fn poll(&mut self) -> Option<ResultWire<Clip>> {
        if !self.job.as_ref()?.is_finished() {
            return None;
        }
        Some(self.job.take()?.join().unwrap_or(Err(DEVICE)))
    }
}
impl Controller {
    pub fn record(&self) -> ResultWire<Recording> {
        if self.current.is_some() || self.tx.is_closed() {
            return Err(DEVICE);
        }
        let cancel = Flag::default();
        let finish = Flag::default();
        let frames = Arc::new(AtomicU32::new(0));
        let aborted = cancel.clone();
        let stop = finish.clone();
        let count = frames.clone();
        let routes = self.routes.clone();
        let job = thread::Builder::new()
            .name("voice-message".into())
            .spawn(move || {
                let samples = queue();
                let failed = Flag::default();
                let mut writer = Recorder::new()?;
                // Processed as in voice activity, as the web processes a
                // recording: push to talk belongs to calls, and its gate
                // would stay shut with no key to open it.
                let mut processor = processing::Capture::new(routes.tuning, false);
                if aborted.load(Ordering::Acquire) || stop.load(Ordering::Acquire) {
                    return Err(SHORT);
                }
                let stream = start(
                    routes.selected[0].as_deref(),
                    true,
                    samples.clone(),
                    failed.clone(),
                )?;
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
                        return Err(DEVICE);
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
                    if processor.process(&mut frame, None).is_err() {
                        return Err(DEVICE);
                    }
                    writer.push(&frame)?;
                    last = Instant::now();
                    count.store(writer.frames, Ordering::Release);
                }
                drop(stream);
                writer.finish()
            })
            .map_err(|_| DEVICE)?;
        Ok(Recording {
            cancel,
            finish,
            frames,
            job: Some(job),
        })
    }
}
/// Opus in Ogg or WebM, at 48 kHz. Anything else is an error before the
/// first block.
pub(super) fn decode(bytes: &[u8], each: Each) -> ResultWire<()> {
    if bytes.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]) {
        return webm::decode(bytes, each);
    }
    if !bytes.starts_with(b"OggS") {
        return Err(INVALID);
    }
    let mut reader = PacketReader::new(Cursor::new(bytes));
    let mut next = || reader.read_packet().map_err(|_| INVALID)?.ok_or(INVALID);
    let head = next()?;
    let mut stream = Stream::open(&head.data)?;
    let start = stream.skip;
    let tags = next()?;
    if !tags.data.starts_with(b"OpusTags") || tags.stream_serial() != head.stream_serial() {
        return Err(INVALID);
    }
    let mut sample = 0;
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
    stop: Flag,
    job: Option<JoinHandle<ResultWire<()>>>,
    /// Plays through a tap instead, as messages' sounds do.
    feed: Option<Feed>,
}
impl std::fmt::Debug for Playback {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Playback")
    }
}
impl Drop for Playback {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release)
    }
}
impl Playback {
    /// Nothing of its own: the sound plays elsewhere.
    fn silent() -> Self {
        Self {
            stop: Flag::default(),
            job: None,
            feed: None,
        }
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
            stop: Flag::default(),
            job: None,
            feed: Some(Feed::through(tap, 0., gain, produce)?),
        })
    }
    pub fn poll(&mut self) -> Option<ResultWire<()>> {
        if let Some(feed) = &mut self.feed {
            return feed.poll();
        }
        if !self.job.as_ref()?.is_finished() {
            return None;
        }
        Some(self.job.take()?.join().unwrap_or(Err(DEVICE)))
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
    pub fn play_clip(&self, clip: Clip) -> ResultWire<Playback> {
        let gain = self.routes.tuning.output_volume as f32 / 100.;
        self.local_stream(gain, move |feed| {
            decode(&clip.bytes, &mut |frames, _| {
                let mono: Vec<f32> = frames.iter().map(|[l, r]| (l + r) * 0.5).collect();
                feed(&mono)
            })
        })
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
    /// Plays one channel on a stream of its own, outside a call. A detached
    /// controller opens no device.
    fn local_stream(
        &self,
        gain: f32,
        produce: impl FnOnce(&mut dyn FnMut(&[f32]) -> ResultWire<()>) -> ResultWire<()>
        + Send
        + 'static,
    ) -> ResultWire<Playback> {
        if self.current.is_some() || self.tx.is_closed() {
            return Err(DEVICE);
        }
        let routes = self.routes.clone();
        let stop = Flag::default();
        let cancel = stop.clone();
        let job = thread::Builder::new()
            .name("voice-playback".into())
            .spawn(move || {
                let failed = Flag::default();
                let samples = queue();
                let mut stream = None;
                let wait = |limit| {
                    let now = Instant::now();
                    loop {
                        if failed.load(Ordering::Acquire)
                            || cancel.load(Ordering::Acquire)
                            || now.elapsed() > Duration::from_secs(3)
                        {
                            return Err(DEVICE);
                        }
                        if samples.lock().unwrap().len() <= limit {
                            return Ok(());
                        }
                        thread::sleep(Duration::from_millis(5));
                    }
                };
                produce(&mut |pcm| {
                    for block in pcm.chunks(N) {
                        wait(N * 4)?;
                        if stream.is_none() {
                            stream = Some(start(
                                routes.selected[1].as_deref(),
                                false,
                                samples.clone(),
                                failed.clone(),
                            )?);
                        }
                        samples
                            .lock()
                            .unwrap()
                            .extend(block.iter().map(|x| (x * gain).clamp(-1., 1.)));
                    }
                    Ok(())
                })?;
                wait(0)?;
                thread::sleep(Duration::from_millis(60));
                Ok(())
            })
            .map_err(|_| DEVICE)?;
        Ok(Playback {
            stop,
            job: Some(job),
            feed: None,
        })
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
    let mut look = 0;
    let done = loop {
        assert!(started.elapsed() < Duration::from_secs(10), "no end");
        if look == 20 {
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
        look += 1;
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

#[test]
fn silent_memo_trims_encoder_delay_and_matches_duration() {
    let mut r = Recorder::new().unwrap();
    assert!(Recorder::new().unwrap().finish().is_err());
    for _ in 0..55 {
        r.push(&[0.; N]).unwrap();
    }
    let clip = r.finish().unwrap();
    assert_eq!(clip.seconds(), 1.1);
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

#[cfg(feature = "fixtures")]
pub fn synthetic_voice_message() -> Clip {
    let mut recorder = Recorder::new().unwrap();
    for _ in 0..50 {
        recorder.push(&[0.; N]).unwrap();
    }
    recorder.finish().unwrap()
}
