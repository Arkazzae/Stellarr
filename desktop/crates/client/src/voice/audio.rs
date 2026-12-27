//! Audio streams for negotiated calls and explicit local capture. Audio callbacks
//! never wait on the network and queues are bounded even during stalls.
#[cfg(target_os = "linux")]
mod cards;
pub(super) mod check;
pub mod level;
pub mod memo;
mod opener;
pub mod player;
mod plugged;
mod port;
mod processing;
#[cfg(target_os = "linux")]
mod pulse;
mod ring;
mod share;
mod side;
mod sink;
pub(super) mod sound;
mod source;
mod strip;
pub mod tap;
use super::{
    DEVICE, ResultWire,
    devices::{DeviceKind, Fallback},
    link::Quality,
    media::{
        jitter::{Jitter, Stereo},
        route::Route,
    },
};
use opener::{Answer, Ask, Opened, Request};
#[cfg(target_os = "linux")]
pub(super) use plugged::watched;
pub(super) use plugged::{Known, Listing, by_label, plugged, tell_apart};
#[cfg(test)]
pub(super) use processing::room_then_voice;
pub(super) use processing::{Noise, Tuning};
pub(super) use ring::Reader;
#[cfg(test)]
pub(super) use ring::ring;
pub(super) use share::{SHARED_RATE, Share};
use std::{
    collections::{HashMap, VecDeque},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, Sender, channel},
    },
    time::{Duration, Instant},
};

pub(super) const N: usize = 960;
type Samples = Arc<Mutex<VecDeque<f32>>>;
type Flag = Arc<AtomicBool>;
fn queue() -> Samples {
    Arc::new(Mutex::new(VecDeque::with_capacity(N * 6)))
}
pub(super) struct Devices {
    // Drop capture first on cancellation or loss of the voice seat.
    microphone: side::Side<source::Source>,
    speaker: side::Side<sink::Sink>,
    /// The person's choices as last routed, to tell a new one from the
    /// call's own switch, which the choices catch up with after.
    chosen: [Option<String>; 2],
    input_epoch: u64,
    changes: Vec<(DeviceKind, Fallback)>,
    /// Where the device thread answers the opens asked of it.
    answer: Sender<Answer<Opened>>,
    answers: Receiver<Answer<Opened>>,
}
impl Default for Devices {
    fn default() -> Self {
        let (answer, answers) = channel();
        #[cfg(test)]
        let listed = !stand_in::installed();
        #[cfg(not(test))]
        let listed = true;
        if listed {
            opener::DEVICES.watch(&answer);
        }
        Self {
            speaker: side::Side::new(Route::speaker(None).exclusive(port::one_at_a_time)),
            microphone: side::Side::new(Route::microphone(None).exclusive(port::one_at_a_time)),
            chosen: Default::default(),
            input_epoch: 0,
            changes: vec![],
            answer,
            answers,
        }
    }
}
/// Asks the device thread for an open, to be answered on `answer`.
fn asking(answer: &Sender<Answer<Opened>>, input: bool) -> impl FnMut(Request) + '_ {
    move |request| {
        let ask = Ask {
            input,
            everywhere: true,
            request,
        };
        #[cfg(test)]
        if stand_in::installed() {
            return stand_in::open(&ask, answer);
        }
        opener::open(ask, answer)
    }
}
/// Stands in for the devices of the calls on a test's own thread: the test
/// speaks into every microphone they open, or lets none open, and hears the
/// speaker it gives them. Without one they go on waiting for it, and the one
/// beside them never opens.
#[cfg(test)]
pub(super) mod stand_in {
    use super::*;
    use crate::voice::media::route::Failure;
    use std::cell::{Cell, RefCell};
    /// An open that waits, and where its answer goes.
    type Waits = (u64, opener::Signs, Sender<Answer<Opened>>);
    /// The speaker a test gives the calls.
    enum Speaker {
        Missing,
        /// What the open one is given to play, once it is, and until when
        /// that was taken.
        There(Option<(ring::Reader, Instant)>),
    }
    thread_local! {
        static MICROPHONES: RefCell<Option<Vec<ring::Writer>>> = const { RefCell::new(None) };
        static LACKS: Cell<Option<Failure>> = const { Cell::new(None) };
        static WAITS: RefCell<Vec<Waits>> = const { RefCell::new(vec![]) };
        static SPEAKER: RefCell<Option<Speaker>> = const { RefCell::new(None) };
    }
    /// Takes the devices' place from here on, with no microphone open.
    pub fn install() {
        MICROPHONES.set(Some(vec![]));
        LACKS.set(None);
        WAITS.take();
        SPEAKER.set(None)
    }
    /// From here on no microphone opens, for this reason, or each does again,
    /// the ones still waited for with them.
    pub fn lacks(why: Option<Failure>) {
        LACKS.set(why);
        if why != Some(Failure::Late) {
            for waits in WAITS.take() {
                settle(waits, why)
            }
        }
    }
    fn settle((ticket, signs, answer): Waits, why: Option<Failure>) {
        let denied = why == Some(Failure::Denied);
        signs.denied.store(denied, Ordering::Release);
        let opened = why.is_none().then(|| {
            let (into, ring) = ring::ring(48_000);
            MICROPHONES.with_borrow_mut(|open| open.get_or_insert_default().push(into));
            Opened::Microphone(source::Source::spoken(ring))
        });
        let _ = answer.send(Answer::Opened {
            input: true,
            ticket,
            opened,
        });
    }
    /// From here on a speaker opens, or none does.
    pub fn speaker(there: bool) {
        SPEAKER.set(Some(match there {
            true => Speaker::There(None),
            false => Speaker::Missing,
        }))
    }
    /// What the open speaker played since last asked, left and right in turn,
    /// at the pace a device would.
    pub fn played() -> Vec<f32> {
        let mut out = vec![];
        SPEAKER.with_borrow_mut(|speaker| {
            if let Some(Speaker::There(Some((ring, until)))) = speaker {
                let ms = until.elapsed().as_millis() as usize;
                *until += Duration::from_millis(ms as u64);
                ring.read(ms * 48 * 2, |sample| out.push(sample));
            }
        });
        out
    }
    pub(super) fn installed() -> bool {
        MICROPHONES.with_borrow(Option::is_some)
    }
    /// How many times a microphone was opened.
    pub fn opened() -> usize {
        MICROPHONES.with_borrow(|open| open.as_ref().map_or(0, Vec::len))
    }
    /// How many microphones a call holds open now.
    pub fn held() -> usize {
        MICROPHONES.with_borrow(|open| {
            let all = open.iter().flatten();
            all.filter(|into| into.is_read()).count()
        })
    }
    /// How many samples the call has taken from the newest microphone.
    pub fn taken() -> usize {
        MICROPHONES.with_borrow(|open| {
            let newest = open.as_ref().and_then(|open| open.last());
            newest.map_or(0, ring::Writer::taken)
        })
    }
    /// What the open microphone hears next.
    pub fn say(samples: &[f32]) {
        MICROPHONES.with_borrow_mut(|open| {
            if let Some(newest) = open.as_mut().and_then(|open| open.last_mut()) {
                newest.write(samples);
            }
        })
    }
    pub(super) fn open(ask: &Ask, answer: &Sender<Answer<Opened>>) {
        let ticket = ask.request.ticket;
        if ask.input {
            let waits = (ticket, ask.request.signs.clone(), answer.clone());
            return match LACKS.get() {
                Some(Failure::Late) => WAITS.with_borrow_mut(|all| all.push(waits)),
                why => settle(waits, why),
            };
        }
        SPEAKER.with_borrow_mut(|speaker| {
            let opened = match speaker {
                None => return,
                Some(Speaker::Missing) => None,
                Some(Speaker::There(played)) => {
                    let (sink, from) = sink::Sink::testing();
                    *played = Some((from, Instant::now()));
                    Some(Opened::Speaker(sink))
                }
            };
            let _ = answer.send(Answer::Opened {
                input: false,
                ticket,
                opened,
            });
        })
    }
}
/// Moves a side to the person's choice. A choice the call has already made
/// itself, by giving way to the system's device or going back to the one
/// before, opens nothing again. `reopen` closes what is open first, as a mute
/// does that came and went between two looks.
fn follow<S>(
    side: &mut side::Side<S>,
    chosen: &mut Option<String>,
    selected: &Option<String>,
    reopen: bool,
    ask: side::Ask<'_>,
) {
    let chose = *chosen != *selected && selected.as_deref() != side.route.chosen();
    chosen.clone_from(selected);
    if reopen {
        side.close();
    }
    if chose {
        side.choose(selected.clone(), ask);
    }
}
impl Devices {
    /// Follows the person's choices.
    pub fn route(&mut self, routes: &super::devices::Routes) {
        let reopen =
            std::mem::replace(&mut self.input_epoch, routes.input_epoch) != routes.input_epoch;
        let [mic, speaker] = &mut self.chosen;
        let answer = &self.answer;
        let mut ask = asking(answer, true);
        follow(
            &mut self.microphone,
            mic,
            &routes.selected[0],
            reopen,
            &mut ask,
        );
        let mut ask = asking(answer, false);
        follow(
            &mut self.speaker,
            speaker,
            &routes.selected[1],
            false,
            &mut ask,
        );
    }
    /// Opens and closes the devices for the seat's state: the microphone
    /// unless `closed`, whether or not the seat hears. A deafened one keeps
    /// the speaker only while a call sound plays, as the web's sounds ignore
    /// deafening. A device that fails gives way or is retried while the call
    /// goes on, with none if need be. Opens are made on the device thread, and
    /// what it answered since is taken first.
    pub fn update(&mut self, closed: bool, deaf: bool, sounding: bool) {
        let now = Instant::now();
        let (mut changes, mut speaker_changes) = (vec![], vec![]);
        let answer = &self.answer;
        while let Ok(told) = self.answers.try_recv() {
            match told {
                Answer::Opened {
                    input: true,
                    ticket,
                    opened,
                } => {
                    let source = opened.and_then(Opened::microphone);
                    let mut ask = asking(answer, true);
                    self.microphone
                        .opened(ticket, source, now, &mut ask, &mut changes);
                }
                Answer::Opened { ticket, opened, .. } => {
                    let sink = opened.and_then(Opened::speaker);
                    let mut ask = asking(answer, false);
                    self.speaker
                        .opened(ticket, sink, now, &mut ask, &mut speaker_changes);
                }
                Answer::Listed(Listing {
                    names: [inputs, outputs],
                    defaults: [input, output],
                    known,
                }) => {
                    let steered = known.server;
                    let mut ask = asking(answer, true);
                    self.microphone
                        .inventory(inputs, input, steered, &mut ask, &mut changes);
                    let mut ask = asking(answer, false);
                    self.speaker.inventory(
                        outputs,
                        output,
                        steered,
                        &mut ask,
                        &mut speaker_changes,
                    );
                }
                Answer::Unlisted => {}
            }
        }
        self.changes
            .extend(changes.drain(..).map(|c| (DeviceKind::Microphone, c)));
        self.changes
            .extend(speaker_changes.drain(..).map(|c| (DeviceKind::Speaker, c)));
        if closed {
            self.microphone.close();
        }
        if deaf && !sounding {
            // The last sound plays out before the speaker closes.
            if self.speaker.stream.as_ref().is_none_or(|s| s.queued() == 0) {
                self.speaker.close();
            }
        } else {
            self.speaker
                .keep(now, &mut asking(answer, false), &mut changes);
            self.changes
                .extend(changes.drain(..).map(|c| (DeviceKind::Speaker, c)));
        }
        if !closed {
            let mut ask = asking(answer, true);
            self.microphone.keep(now, &mut ask, &mut changes);
            self.changes
                .extend(changes.drain(..).map(|c| (DeviceKind::Microphone, c)));
        }
    }
    /// What the call did about its devices since last asked.
    pub fn changes(&mut self) -> std::vec::Drain<'_, (DeviceKind, Fallback)> {
        self.changes.drain(..)
    }
    /// Whether the speaker is being opened, and the call's own sounds
    /// should wait for it.
    pub fn speaker_opening(&self) -> bool {
        self.speaker.stream.is_none() && self.speaker.waiting()
    }
    /// The open speaker, which the mixer keeps fed.
    pub fn speaker(&mut self) -> Option<&mut sink::Sink> {
        self.speaker.stream.as_mut()
    }
    /// Whether the call was told that it has no microphone, and none has
    /// opened since: nobody hears this side.
    pub fn speechless(&self) -> bool {
        self.microphone.route.problem().is_some()
    }
    /// What the open microphone has recorded, for the encoder.
    pub fn microphone(&mut self) -> Option<&mut ring::Reader> {
        self.microphone.stream.as_mut().map(source::Source::frames)
    }
}
/// A microphone outside a call, as a voice message's, into `samples` at
/// 48 kHz.
fn start(name: Option<&str>, samples: Samples, failed: Flag) -> ResultWire<port::Stream> {
    #[cfg(target_os = "macos")]
    if !super::permission::allowed(&super::permission::MICROPHONE, || true) {
        return Err(DEVICE);
    }
    let denied = Flag::default();
    let open = |name| {
        let port = port::Port::find(name, true, &denied)?;
        let queued = Queued {
            samples: samples.clone(),
            rate: port.rate,
            channels: port.channels,
            phase: 0,
        };
        port.record(queued, failed.clone(), &denied)
    };
    // The first Linux release kept a choice under a name of ALSA's, which is
    // no device of the sound server's.
    open(name).or_else(|fault| match name {
        Some(_) if cfg!(target_os = "linux") => open(None),
        _ => Err(fault),
    })
}
/// A microphone's first channel on its way into a queue, as many samples as
/// 48 kHz takes.
struct Queued {
    samples: Samples,
    rate: u32,
    channels: usize,
    phase: u32,
}
impl port::Records for Queued {
    fn take<T: cpal::SizedSample>(&mut self, data: &[T])
    where
        f32: cpal::FromSample<T>,
    {
        let Ok(mut q) = self.samples.try_lock() else {
            return;
        };
        for frame in data.chunks_exact(self.channels) {
            self.phase += 48000;
            while self.phase >= self.rate {
                self.phase -= self.rate;
                if q.len() == N * 6 {
                    q.pop_front();
                }
                q.push_back(frame[0].to_sample::<f32>());
            }
        }
    }
}
/// Whether the system refused the device, as Windows does while its privacy
/// settings keep the microphone from apps, rather than failed to open it.
fn refused(error: &impl std::fmt::Display) -> bool {
    let text = error.to_string();
    text.contains("0x80070005") || text.contains("Permission denied")
}
/// Marks a refusal on the error's way to the log.
fn failing<E: std::fmt::Display>(denied: &Flag) -> impl Fn(E) -> String {
    move |error| {
        if refused(&error) {
            denied.store(true, Ordering::Release);
        }
        error.to_string()
    }
}
fn active_voice(samples: &[f32]) -> bool {
    samples.iter().map(|x| x * x).sum::<f32>() > 0.0001 * samples.len() as f32
}
/// Holds a person's packets until their turn and decodes them then, repairing
/// what was lost: their voice in one channel, as it is sent, and the sound of
/// a shared screen or a bot in two.
enum Waiting {
    Voice(Jitter),
    Shared(Stereo),
}
impl Waiting {
    fn new(stereo: bool) -> Option<Self> {
        if stereo {
            Stereo::stereo().map(Self::Shared)
        } else {
            Jitter::opus().map(Self::Voice)
        }
    }
    fn shared(&self) -> bool {
        matches!(self, Self::Shared(_))
    }
    fn push(&mut self, packet: Packet) {
        let Packet {
            seq,
            time,
            arrival,
            payload,
        } = packet;
        match self {
            Self::Voice(jitter) => jitter.push(seq, time, arrival, payload),
            Self::Shared(jitter) => jitter.push(seq, time, arrival, payload),
        }
    }
}
struct TrackAudio {
    waiting: Waiting,
    /// The person's own suppressor and gate, on a voice only.
    strip: strip::Strip,
    eq: processing::Playback,
    /// How they sound to you, as of their last packet.
    person: super::people::Preference,
    /// The person's level, and the one the last 20 ms ended at: a change
    /// ramps over the next 20 ms instead of jumping.
    volume: f32,
    applied: f32,
}
impl TrackAudio {
    /// The next 20 ms of it, a voice's through its stages and the same on both
    /// sides: none when it had nothing, else whether a voice speaks in it.
    fn next(&mut self, now: Instant, out: &mut [sound::Pair; N]) -> Option<bool> {
        let mut pcm = [0f32; N];
        match &mut self.waiting {
            Waiting::Shared(jitter) => {
                let sounds = jitter.pull(now, out) || out.iter().any(|pair| *pair != [0.; 2]);
                return sounds.then_some(false);
            }
            Waiting::Voice(jitter) => {
                if !jitter.pull(now, &mut pcm) && pcm.iter().all(|&x| x == 0.) {
                    return None;
                }
            }
        }
        // Whether they speak is read from the sound as it comes, as the
        // web's ring listens to the stream.
        let speaking = active_voice(&pcm);
        let stages = strip::Switches {
            suppress: self.person.suppressed,
            gate: self.person.gated,
        };
        self.strip.process(&mut pcm, stages);
        self.eq.process(&mut pcm);
        *out = pcm.map(|x| [x; 2]);
        Some(speaking)
    }
}
/// A packet of a person's sound as it arrived: its RTP sequence number and
/// media time at 48 kHz, both extended past wrapping.
pub(super) struct Packet {
    pub seq: u64,
    pub time: u64,
    pub arrival: Instant,
    pub payload: Vec<u8>,
}
/// 20 ms the microphone recorded: its media time at 48 kHz, when it was
/// recorded, and the packet, if the gate let anything out.
pub(super) struct Spoken {
    pub time: u64,
    pub recorded: Instant,
    pub packet: Option<Vec<u8>>,
}
/// One frame's length.
const FRAME_TIME: Duration = Duration::from_millis(20);
/// The most the microphone may have waiting when the call reads it: more,
/// after the loop was held up, loses its oldest rather than going out late.
const BACKLOG: usize = 5 * N;
/// The most frames one call to `play` mixes, as after the loop was held up.
const MOST_FRAMES: usize = 6;
/// How long a new noise mode must stay chosen before the capture takes it,
/// as the web's NOISE_SETTLE_MS: running through the list builds no engine
/// for the modes passed on the way.
const NOISE_SETTLE: Duration = Duration::from_millis(700);
/// A pause between frames this long means the microphone was shut.
const SHUT: Duration = Duration::from_millis(200);
/// The most silence the capture catches up on after it: enough for the
/// longest hangover and the gate's lookahead to run out.
const IDLE_MOST: Duration = Duration::from_millis(1500);
/// How often a microphone that is open but lets nothing through sends a
/// frame of silence. The web's never stops sending, and its call warns that
/// a person's sound is not arriving once no packet of theirs came between
/// two looks at least 500 ms apart (webrtcSfuHealth.ts), with this pause of
/// Opus's own silence in mind.
const STILL: Duration = Duration::from_millis(400);
pub(super) struct Mixer {
    /// The capture's detector hears speech in the frame just sent.
    pub speaking: bool,
    tuning: Tuning,
    /// Push to talk, which the capture's gate is built for.
    ptt: bool,
    /// The noise mode the capture runs, and a newer choice while it settles.
    noise: Noise,
    pending: Option<(Noise, Instant)>,
    /// The microphone the capture was built for.
    input: Option<String>,
    capture: processing::Capture,
    /// When the capture last had a frame from the microphone.
    heard: Option<Instant>,
    /// The last frame's media time and when it was recorded, and samples
    /// dropped since.
    clock: Option<(u64, Instant)>,
    dropped: u64,
    /// Whether that frame was the microphone's, which the next follows on
    /// from; one made while it gave none is a point on the clock alone.
    flowing: bool,
    /// When what was last sent was recorded.
    sent: Option<Instant>,
    /// The link's loss, as the encoder's in-band FEC plans for it, and its
    /// confirmed tier, which the voice's rate follows.
    loss: f32,
    link: Quality,
    /// The call is encrypted: neither the size of a packet nor its time may
    /// tell when somebody speaks, as on the web (encryptedMedia.ts). One
    /// goes out every 20 ms, and the rate alone gives its size.
    sealed: bool,
    epoch: u64,
    encoder: opus::Encoder,
    peers: HashMap<String, TrackAudio>,
    /// When the next frame is due while no speaker is open.
    due: Option<Instant>,
}
impl Mixer {
    pub fn new() -> ResultWire<Self> {
        Ok(Self {
            speaking: false,
            tuning: Tuning::default(),
            ptt: false,
            noise: Noise::default(),
            pending: None,
            input: None,
            capture: processing::Capture::new(Tuning::default(), false),
            heard: None,
            clock: None,
            dropped: 0,
            flowing: false,
            sent: None,
            loss: 0.,
            link: Quality::Unknown,
            sealed: false,
            epoch: u64::MAX,
            encoder: {
                let mut encoder =
                    opus::Encoder::new(48000, opus::Channels::Mono, opus::Application::Voip)
                        .map_err(|_| DEVICE)?;
                // Each packet carries a coarser copy of the one before, for a
                // receiver that lost it, as the web's useinbandfec=1.
                encoder.set_inband_fec(true).map_err(|_| DEVICE)?;
                encoder
            },
            peers: HashMap::new(),
            due: None,
        })
    }
    /// The tuning the capture runs: the chosen one with the settled noise mode.
    fn capture_tuning(&self) -> Tuning {
        Tuning {
            noise: self.noise,
            ..self.tuning
        }
    }
    pub fn configure(&mut self, r: &super::devices::Routes) -> ResultWire<()> {
        let before = self.capture_tuning();
        // The first settings a call starts with apply at once; a later
        // choice waits to settle.
        if self.epoch == u64::MAX || r.tuning.noise == self.noise {
            (self.noise, self.pending) = (r.tuning.noise, None);
        } else if self.pending.is_none_or(|(mode, _)| mode != r.tuning.noise) {
            self.pending = Some((r.tuning.noise, Instant::now()));
        }
        self.settle();
        // Settings apply in place: the encoder takes a new rate as it goes,
        // and only another sound profile builds the voices' EQ again. The
        // output level is a gain on the mix, so moving it touches nothing.
        let first = self.epoch == u64::MAX;
        let old = std::mem::replace(&mut self.tuning, r.tuning);
        self.epoch = r.input_epoch;
        if first || old.opus != r.tuning.opus {
            self.pace()?;
        }
        if (old.profile, old.eq, old.compression)
            != (r.tuning.profile, r.tuning.eq, r.tuning.compression)
        {
            for t in self.peers.values_mut() {
                t.eq = processing::Playback::new(self.tuning);
            }
        }
        // Another microphone starts the chain afresh, as the web builds a new
        // capture for it. A mute closes and reopens the same one, and the
        // chain carries on with what it has learnt of the room, as the web's
        // runs on behind its track switch. Otherwise only a change of
        // processors, or a gate that comes or goes, rebuilds it; the gain
        // and the dial change in place.
        let now = self.capture_tuning();
        let was_ptt = std::mem::replace(&mut self.ptt, r.ptt);
        if self.input != r.selected[0]
            || processing::Capture::rebuilds((before, was_ptt), (now, r.ptt))
        {
            self.input.clone_from(&r.selected[0]);
            self.capture = processing::Capture::new(now, r.ptt);
        } else {
            self.capture.retune(now);
        }
        Ok(())
    }
    /// How loud the microphone was in the frame last cleaned, for an
    /// activity that hears its level.
    pub fn level(&self) -> f32 {
        self.capture.level()
    }
    /// Hands the capture a noise mode that has stayed chosen long enough.
    fn settle(&mut self) {
        if let Some((mode, since)) = self.pending
            && since.elapsed() >= NOISE_SETTLE
        {
            (self.noise, self.pending) = (mode, None);
        }
    }
    /// Takes a person's packet into their jitter buffer, to be decoded when
    /// its turn comes. A voice runs through the stages they have on, then
    /// the shared EQ, as the web's strip; screen and bot audio keep their
    /// two channels and take only the level.
    pub fn push(
        &mut self,
        mid: &str,
        packet: Packet,
        person: super::people::Preference,
        stereo: bool,
    ) {
        if (self.peers.get(mid)).is_some_and(|t| t.waiting.shared() != stereo) {
            self.peers.remove(mid);
        }
        if !self.peers.contains_key(mid)
            && self.peers.len() < 64
            && let Some(waiting) = Waiting::new(stereo)
        {
            let volume = f32::from(person.volume) / 100.;
            let stages = strip::Switches {
                suppress: person.suppressed && !stereo,
                gate: person.gated && !stereo,
            };
            self.peers.insert(
                mid.into(),
                TrackAudio {
                    waiting,
                    strip: strip::Strip::new(stages),
                    eq: processing::Playback::new(self.tuning),
                    person,
                    volume,
                    applied: volume,
                },
            );
        }
        if let Some(t) = self.peers.get_mut(mid) {
            t.person = person;
            t.volume = f32::from(person.volume) / 100.;
            t.waiting.push(packet);
        }
    }
    /// Drops every voice, as when deafened.
    pub fn clear(&mut self) {
        self.peers.clear()
    }
    /// Keeps only the voices `keep` names: one that is gone, or now carries
    /// someone else, starts afresh; the others play on undisturbed.
    pub fn keep(&mut self, keep: impl Fn(&str) -> bool) {
        self.peers.retain(|mid, _| keep(mid));
    }
    /// Keeps the speaker fed, a frame at a time, up to the level it asks
    /// for: each voice's next 20 ms out of its jitter buffer and through its
    /// strip, the soundboard, then the call's own sounds. With no speaker
    /// open the voices play on unheard at the clock's pace, so they neither
    /// pile up nor stop showing who speaks. `heard` learns each voice that
    /// speaks in a frame.
    pub fn play(
        &mut self,
        speaker: Option<&mut sink::Sink>,
        opening: bool,
        board: &mut super::board::Stage,
        sounds: &mut super::fx::Player,
        now: Instant,
        mut heard: impl FnMut(&str),
    ) {
        let Some(speaker) = speaker else {
            let mut due = self.due.unwrap_or(now);
            // Long held up, the frames missed are skipped, not caught up on.
            if now.saturating_duration_since(due) > MOST_FRAMES as u32 * FRAME_TIME {
                due = now;
            }
            // While the speaker opens, the call's own sounds wait for it
            // to start them; the voices go on in time.
            while due <= now {
                let sounds = (!opening).then_some(&mut *sounds);
                self.frame(board, sounds, now, due, &mut heard);
                due += FRAME_TIME;
            }
            self.due = Some(due);
            return;
        };
        self.due = None;
        for _ in 0..MOST_FRAMES {
            if !speaker.wants(now) {
                break;
            }
            let delay = speaker.delay_ms();
            let mixed = self.frame(
                board,
                Some(&mut *sounds),
                now,
                now + Duration::from_millis(delay.into()),
                &mut heard,
            );
            let out = speaker.plays(&mixed);
            speaker.push(&out);
            if self.tuning.echo_cancellation {
                self.capture.reference(&out, delay as i32);
            }
        }
    }
    /// The next 20 ms for the speaker, to be heard `at`: voices, the same
    /// on both sides, and a shared screen's sound at the output level, then
    /// the soundboard, the call's own sounds and what plays beside it, each at
    /// its own level alone, as on the web.
    fn frame(
        &mut self,
        board: &mut super::board::Stage,
        sounds: Option<&mut super::fx::Player>,
        now: Instant,
        at: Instant,
        heard: &mut impl FnMut(&str),
    ) -> [sound::Pair; N] {
        let mut sum = [[0f32; 2]; N];
        let mut next = [[0f32; 2]; N];
        for (mid, t) in &mut self.peers {
            match t.next(now, &mut next) {
                None => {
                    t.applied = t.volume;
                    continue;
                }
                Some(true) => heard(mid),
                Some(false) => {}
            }
            let (from, to) = (t.applied, t.volume);
            for (i, (p, [left, right])) in sum.iter_mut().zip(next).enumerate() {
                let level = from + (to - from) * (i + 1) as f32 / N as f32;
                p[0] += left * level;
                p[1] += right * level;
            }
            t.applied = to;
        }
        let level = |x: f32| x * self.tuning.output_volume as f32 / 100.;
        let mut out = sum.map(|pair| pair.map(level));
        board.mix(&mut out, at);
        if let Some(sounds) = sounds {
            sounds.mix(&mut out);
        }
        out.map(|pair| pair.map(|x| x.clamp(-1., 1.)))
    }
    /// Cleans and encodes what the microphone recorded since last asked,
    /// 20 ms at a time and `most` samples in all; `held` is push to talk's
    /// hold on the gate. Too much waiting, after the loop was held up, loses
    /// its oldest.
    pub fn encode(
        &mut self,
        frames: &mut ring::Reader,
        most: usize,
        held: Option<bool>,
        now: Instant,
    ) -> Vec<Spoken> {
        let mut waiting = frames.available().min(most);
        if waiting > BACKLOG {
            let gone = waiting - BACKLOG;
            frames.read(gone, |_| {});
            self.dropped += gone as u64;
            waiting = BACKLOG;
        }
        let mut spoken = vec![];
        let mut pcm = [0.; N];
        while waiting >= N {
            let mut i = 0;
            frames.read(N, |s| {
                pcm[i] = s;
                i += 1;
            });
            waiting -= N;
            // When its last sample was recorded, by what is still waiting.
            let after = Duration::from_micros(waiting as u64 * 1_000 / 48);
            let recorded = now.checked_sub(after).unwrap_or(now);
            let time = self.stamp(recorded);
            self.flowing = true;
            // Silence takes the place of a frame the gate held back, so the
            // voice's own frames keep their packets and their times.
            let packet = self
                .encode_frame(&mut pcm, held, recorded)
                .or_else(|| self.silence(recorded));
            if packet.is_some() {
                self.sent = Some(recorded);
            }
            spoken.push(Spoken {
                time,
                recorded,
                packet,
            });
        }
        spoken
    }
    /// The call encrypts from now on, for good.
    pub fn seal(&mut self) -> ResultWire<()> {
        self.sealed = true;
        self.encoder.set_vbr(false).map_err(|_| DEVICE)
    }
    /// A frame of silence, made here and not of what the microphone hears,
    /// once nothing was sent for a while before `at`; in an encrypted call
    /// for every frame the voice does not take. It goes through the voice's
    /// encoder, as the web's silence does, so the decoders on the other side
    /// stay in step with it.
    fn silence(&mut self, at: Instant) -> Option<Vec<u8>> {
        if !self.sealed
            && self
                .sent
                .is_some_and(|then| at.saturating_duration_since(then) < STILL)
        {
            return None;
        }
        self.encoder.encode_vec_float(&[0.; N], 1275).ok()
    }
    /// No microphone is open: its device is still opening, or went away.
    pub fn unfed(&mut self) {
        self.flowing = false
    }
    /// The same for an open microphone that gives no frames to put it in
    /// place of. Asked for every 20 ms, at the call's tick.
    pub fn idle(&mut self, now: Instant) -> Option<Spoken> {
        if self.flowing
            && self
                .clock
                .is_some_and(|(_, then)| now.saturating_duration_since(then) <= SHUT)
        {
            return None;
        }
        let packet = self.silence(now)?;
        let time = self.stamp(now);
        (self.flowing, self.sent) = (false, Some(now));
        Some(Spoken {
            time,
            recorded: now,
            packet: Some(packet),
        })
    }
    /// The media time of a frame recorded `at`: the next one after the last
    /// while the samples flow, past any that were dropped; after a gap, as
    /// a mute or another device leaves, as much later as the clock says, so
    /// a receiver takes the gap for silence, not for delay.
    fn stamp(&mut self, at: Instant) -> u64 {
        let time = match self.clock {
            Some((last, then)) => {
                let gap = at.saturating_duration_since(then);
                if gap > SHUT || !self.flowing {
                    let n = N as u64;
                    let mut on = gap.as_micros() as u64 * 48 / 1_000;
                    if self.sealed {
                        // The media time of silence is told in whole frames,
                        // as a microphone's is.
                        on = (on + n / 2) / n * n;
                    }
                    last + on.max(n)
                } else {
                    last + N as u64 + self.dropped
                }
            }
            None => 0,
        };
        (self.clock, self.dropped) = (Some((time, at)), 0);
        time
    }
    /// The link's loss towards the media server, as a fraction, from its
    /// latest reading: the encoder spends more on FEC while packets go
    /// missing. Loss counts at once; it is forgotten slowly.
    pub fn link_loss(&mut self, fraction: f32) {
        let before = self.planned_loss();
        self.loss = fraction.clamp(0., 1.).max(self.loss * 0.8);
        let now = self.planned_loss();
        if now != before {
            let _ = self.encoder.set_packet_loss_perc(now);
        }
    }
    /// The longest delay a sound that is played here aims for, in ms.
    pub fn longest_delay(&self) -> f32 {
        let delays = self.peers.values().map(|track| match &track.waiting {
            Waiting::Voice(jitter) => jitter.target_ms(),
            Waiting::Shared(jitter) => jitter.target_ms(),
        });
        delays.fold(0., f32::max)
    }
    /// The loss as the encoder plans for it, in percent.
    pub fn planned_loss(&self) -> i32 {
        (self.loss * 100.).round().min(25.) as i32
    }
    /// The link's confirmed tier: a worse one leaves the voice less to send,
    /// from its next frame on.
    pub fn link_tier(&mut self, tier: Quality) {
        if std::mem::replace(&mut self.link, tier) != tier {
            let _ = self.pace();
        }
    }
    /// The most the voice sends now, in bits a second, less what carries it.
    pub fn voice_rate(&self) -> i32 {
        self.tuning.voice_rate(self.link)
    }
    fn pace(&mut self) -> ResultWire<()> {
        self.encoder
            .set_bitrate(opus::Bitrate::Bits(self.voice_rate()))
            .map_err(|_| DEVICE)
    }
    /// Cleans one frame of the microphone, recorded `at`, and encodes it
    /// when the gate lets it out; `held` is push to talk's hold on the gate.
    pub fn encode_frame(
        &mut self,
        pcm: &mut [f32; N],
        held: Option<bool>,
        at: Instant,
    ) -> Option<Vec<u8>> {
        let before = self.capture_tuning();
        self.settle();
        if before.noise != self.noise {
            self.capture = processing::Capture::new(self.capture_tuning(), self.ptt);
        }
        // While the microphone is shut the web's chain runs on behind a
        // disabled track, on silence. Catch up on it, so that the gate's
        // lookahead lets out nothing heard before and the detector has let
        // go of a voice the mute cut off.
        if let Some(gap) = self
            .heard
            .replace(at)
            .map(|last| at.saturating_duration_since(last))
            && gap > SHUT
        {
            let frames = gap.min(IDLE_MOST).as_millis() / 20;
            self.capture.idle(frames as usize);
        }
        let sends = self.capture.process(pcm, held).ok()?;
        self.speaking = self.capture.speaking();
        if !sends {
            return None;
        }
        self.encoder.encode_vec_float(pcm, 1275).ok()
    }
}
#[cfg(test)]
impl Mixer {
    /// A capture with the gate off, for tests that send silence: the gate,
    /// on by default as on the web, would rightly send nothing.
    pub fn ungated() -> Self {
        Self::ungated_at(0)
    }
    /// The same at a chosen quality of the voice.
    pub fn ungated_at(opus: u8) -> Self {
        let mut mix = Self::new().unwrap();
        let mut r = super::devices::Routes::default();
        (r.tuning.input_gate, r.tuning.opus) = (false, opus);
        mix.configure(&r).unwrap();
        mix
    }
    /// One frame of a microphone, as `encode` takes it from the device.
    pub fn hear(&mut self, pcm: &[f32; N], held: Option<bool>, now: Instant) -> Vec<Spoken> {
        let (mut mic, mut frames) = ring::ring(48_000);
        mic.write(pcm);
        self.encode(&mut frames, usize::MAX, held, now)
    }
    /// The next frame as the speaker would get it, with no soundboard or
    /// call sounds: voices alone, which are the same on both sides.
    pub fn mix_once(&mut self, now: Instant) -> [f32; N] {
        self.frame(&mut Default::default(), None, now, now, &mut |_| {})
            .map(|[left, right]| {
                assert_eq!(left, right);
                left
            })
    }
    /// Frames played from packets so far by every voice that is not a
    /// screen's sound.
    pub fn voices_played(&self) -> u64 {
        self.peers
            .values()
            .filter_map(|t| match &t.waiting {
                Waiting::Voice(jitter) => Some(jitter.stats.played),
                Waiting::Shared(_) => None,
            })
            .sum()
    }
    /// A voice's delay held now and the delay its buffer aims for, in ms.
    pub fn delay(&self, mid: &str) -> Option<(f32, f32)> {
        match &self.peers.get(mid)?.waiting {
            Waiting::Voice(jitter) => Some((jitter.delay_ms(), jitter.target_ms())),
            Waiting::Shared(jitter) => Some((jitter.delay_ms(), jitter.target_ms())),
        }
    }
}
#[cfg(test)]
fn packet(seq: u64, arrival: Instant, payload: Vec<u8>) -> Packet {
    Packet {
        seq,
        time: seq * N as u64,
        arrival,
        payload,
    }
}
#[test]
fn only_a_refusal_by_the_system_counts_as_one() {
    // What Windows, then ALSA say of a microphone they keep from the app.
    for (why, refusal) in [
        ("Access is denied. (0x80070005)", true),
        ("snd_pcm_open: Permission denied (13)", true),
        ("there is none", false),
        ("The requested device is no longer available.", false),
        ("Device or resource busy (16)", false),
    ] {
        let denied = Flag::default();
        assert_eq!(failing(&denied)(why), why);
        assert_eq!(denied.load(Ordering::Acquire), refusal, "{why}");
    }
}
#[test]
fn silent_opus_round_trip_without_hardware() {
    let mut mix = Mixer::ungated();
    let start = Instant::now();
    let mut heard = vec![];
    for i in 0..10 {
        let now = start + i * FRAME_TIME;
        let payload = mix.encode_frame(&mut [0.; N], None, now).unwrap();
        mix.push(
            "mic",
            packet(i.into(), now, payload),
            Default::default(),
            false,
        );
        heard.extend(mix.mix_once(now));
    }
    assert!(mix.voices_played() >= 8);
    assert!(heard.iter().all(|v| v.abs() < 0.01));
}

#[test]
fn each_persons_stages_run_on_their_own_voice_alone() {
    use super::people::Preference;
    let mut mix = Mixer::new().unwrap();
    let mut encoder =
        opus::Encoder::new(48000, opus::Channels::Mono, opus::Application::Voip).unwrap();
    let packets: Vec<Vec<u8>> = (0..20)
        .map(|i| {
            let pcm: Vec<f32> = (0..N)
                .map(|j| ((i * N + j) as f32 * 0.02).sin() * 0.2)
                .collect();
            encoder.encode_vec_float(&pcm, 1275).unwrap()
        })
        .collect();
    // What arrives, and what a voice with no stages makes of it.
    let mut decoder = opus::Decoder::new(48000, opus::Channels::Mono).unwrap();
    let decoded: Vec<Vec<f32>> = packets
        .iter()
        .map(|p| {
            let mut pcm = [0.; 5760];
            let n = decoder.decode_float(p, &mut pcm, false).unwrap();
            pcm[..n].to_vec()
        })
        .collect();
    // A shared screen's sound is decoded in stereo, here the same twice.
    let mut decoder = opus::Decoder::new(48000, opus::Channels::Stereo).unwrap();
    let shared: Vec<f32> = packets
        .iter()
        .flat_map(|p| {
            let mut pairs = [[0.; 2]; N];
            let sides = pairs.as_flattened_mut();
            assert_eq!(decoder.decode_float(p, sides, false).unwrap(), N);
            pairs.map(|pair| pair[0])
        })
        .collect();
    let after = |stages: strip::Switches| {
        let mut strip = strip::Strip::new(stages);
        let mut eq = processing::Playback::new(mix.tuning);
        decoded
            .iter()
            .flat_map(|pcm| {
                let mut pcm = pcm.clone();
                strip.process(&mut pcm, stages);
                eq.process(&mut pcm);
                pcm
            })
            .collect::<Vec<f32>>()
    };
    let plain = after(strip::Switches::default());
    let cleaned = after(strip::Switches {
        suppress: true,
        gate: false,
    });
    let suppressed = Preference {
        suppressed: true,
        ..Default::default()
    };
    // Packets come every 20 ms and each voice is taken 20 ms at a time, so
    // the buffers hold their target and pass every frame through whole.
    let start = Instant::now();
    let mut heard: HashMap<&str, Vec<f32>> = HashMap::new();
    for i in 0..23u32 {
        let now = start + i * FRAME_TIME;
        if let Some(bytes) = packets.get(i as usize) {
            // Mira also gates halfway; Emil's strip never notices, and a
            // shared screen's sound takes no stages.
            let mira = Preference {
                gated: i >= 10,
                ..suppressed
            };
            let arrived = || packet(i.into(), now, bytes.clone());
            mix.push("mira", arrived(), mira, false);
            mix.push("emil", arrived(), Default::default(), false);
            mix.push("screen", arrived(), suppressed, true);
        }
        for mid in ["mira", "emil", "screen"] {
            let mut pcm = [[0.; 2]; N];
            let track = mix.peers.get_mut(mid).unwrap();
            if track.next(now, &mut pcm).is_some() {
                let left = pcm.map(|[left, right]| {
                    assert_eq!(left, right, "{mid} has one channel");
                    left
                });
                heard.entry(mid).or_default().extend(left);
            }
        }
    }
    let same = |a: &[f32], b: &[f32]| {
        a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.to_bits() == y.to_bits())
    };
    assert!(same(&heard["emil"][..20 * N], &plain));
    assert!(same(&heard["screen"][..20 * N], &shared));
    // The frame played as the tenth packet comes is the ninth: Mira's gate
    // is on from there.
    assert!(same(&heard["mira"][..9 * N], &cleaned[..9 * N]));
    assert!(!same(&heard["mira"][..9 * N], &plain[..9 * N]));
    assert_eq!(
        mix.peers["mira"].strip.on(),
        strip::Switches {
            suppress: true,
            gate: true
        }
    );
}

#[test]
fn a_new_output_level_plays_on_without_a_break() {
    let mut encoder =
        opus::Encoder::new(48000, opus::Channels::Mono, opus::Application::Voip).unwrap();
    let mut r = super::devices::Routes::default();
    let (mut steady, mut moved) = (Mixer::new().unwrap(), Mixer::new().unwrap());
    steady.configure(&r).unwrap();
    moved.configure(&r).unwrap();
    let start = Instant::now();
    for i in 0..30u32 {
        let pcm: Vec<f32> = (0..N)
            .map(|j| ((i as usize * N + j) as f32 * 0.03).sin() * 0.3)
            .collect();
        let payload = encoder.encode_vec_float(&pcm, 1275).unwrap();
        let now = start + i * FRAME_TIME;
        for mix in [&mut steady, &mut moved] {
            mix.push(
                "mira",
                packet(i.into(), now, payload.clone()),
                Default::default(),
                false,
            );
        }
        if i == 15 {
            r.tuning.output_volume = 50;
            moved.configure(&r).unwrap();
        }
        let (a, b) = (steady.mix_once(now), moved.mix_once(now));
        let level = if i >= 15 { 0.5 } else { 1. };
        assert!(
            a.iter().zip(b).all(|(a, b)| (a * level - b).abs() < 1e-6),
            "frame {i}"
        );
    }
    assert!(moved.voices_played() > 20);
}

#[test]
fn the_output_level_leaves_the_soundboard_at_its_own() {
    let clip = super::board::Pcm(vec![[0.5, 0.25]; N * 8].into());
    let mut board = super::board::Stage::auditioning(clip, 50);
    let mut mixer = Mixer::new().unwrap();
    let mut routes = super::devices::Routes::default();
    for output in [100, 40, 0] {
        routes.tuning.output_volume = output;
        mixer.configure(&routes).unwrap();
        let now = Instant::now();
        let frame = mixer.frame(&mut board, None, now, now, &mut |_| {});
        assert_eq!(frame, [[0.25, 0.125]; N], "at {output}%");
    }
}

#[test]
fn a_film_beside_the_call_is_taken_out_of_the_microphone() {
    // What an open microphone sends of a film, in dB of what it picked up.
    let sent = |cancels: bool| {
        let taps = tap::Taps::testing();
        let film = taps.open(tap::Kind::Game);
        let mut sounds = super::fx::Player::on(taps);
        sounds.take_taps();
        let mut mix = Mixer::new().unwrap();
        let mut r = super::devices::Routes::default();
        (r.tuning.input_gate, r.tuning.auto_gain_control) = (false, false);
        (r.tuning.noise, r.tuning.echo_cancellation) = (Noise::Off, cancels);
        mix.configure(&r).unwrap();
        let (mut speaker, mut room) = sink::Sink::testing();
        let (start, mut seed) = (Instant::now(), 7u32);
        let (mut heard, mut left) = (0., 0.);
        for k in 0..400u32 {
            let sound: Vec<f32> = (0..2 * N)
                .map(|_| {
                    seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                    ((seed >> 8) as f32 / (1 << 24) as f32 - 0.5) * 0.4
                })
                .collect();
            film.push(48_000, 2, &sound);
            mix.play(
                Some(&mut speaker),
                false,
                &mut Default::default(),
                &mut sounds,
                start + k * FRAME_TIME,
                |_| {},
            );
            let (mut mic, mut at) = ([0f32; N], 0);
            room.read(2 * N, |x| {
                mic[at / 2] += x * 0.3;
                at += 1;
            });
            let energy = |frame: &[f32; N]| frame.iter().map(|x| x * x).sum::<f32>();
            let picked = energy(&mic);
            mix.capture.process(&mut mic, None).unwrap();
            if k >= 350 {
                heard += picked;
                left += energy(&mic);
            }
        }
        assert!(heard > 1., "the room plays the film, {heard}");
        10. * (left / heard).max(1e-9).log10()
    };
    let (with, without) = (sent(true), sent(false));
    assert!(without > -1., "{without} dB with nothing to take it out");
    assert!(with < -20., "{with} dB left");
}

#[test]
fn the_microphone_is_read_whole_and_timed_by_its_samples() {
    let mut mix = Mixer::ungated();
    let (mut mic, mut frames) = ring::ring(48_000);
    let start = Instant::now();
    let times = |spoken: &[Spoken]| spoken.iter().map(|s| s.time).collect::<Vec<_>>();
    // All that waits goes, a frame apart in media time.
    mic.write(&[0.; 3 * N]);
    let spoken = mix.encode(&mut frames, usize::MAX, None, start);
    assert_eq!(times(&spoken), [0, 960, 1920]);
    assert!(spoken.iter().all(|s| s.packet.is_some()));
    assert!(spoken[0].recorded < spoken[2].recorded && spoken[2].recorded == start);
    // Half a frame waits for the rest.
    mic.write(&[0.; N / 2]);
    assert!(
        mix.encode(&mut frames, usize::MAX, None, start + FRAME_TIME)
            .is_empty()
    );
    // The loop was held up for a second: only the newest 100 ms go out,
    // timed as late as they were recorded.
    mic.write(&[0.; 48_000 - N / 2]);
    let spoken = mix.encode(
        &mut frames,
        usize::MAX,
        None,
        start + Duration::from_secs(1),
    );
    assert_eq!(times(&spoken), [46_080, 47_040, 48_000, 48_960, 49_920]);
    // After two seconds muted the time moves on with the clock.
    mic.write(&[0.; N]);
    let spoken = mix.encode(
        &mut frames,
        usize::MAX,
        None,
        start + Duration::from_secs(3),
    );
    assert_eq!(times(&spoken), [49_920 + 96_000]);
}

#[test]
fn the_encoder_plans_for_the_loss_it_is_told_of() {
    let mut mix = Mixer::ungated();
    assert!(mix.encoder.get_inband_fec().unwrap());
    mix.link_loss(0.12);
    assert_eq!(mix.encoder.get_packet_loss_perc().unwrap(), 12);
    // Forgotten slowly, a reading at a time.
    mix.link_loss(0.);
    assert_eq!(mix.encoder.get_packet_loss_perc().unwrap(), 10);
    for _ in 0..30 {
        mix.link_loss(0.);
    }
    assert_eq!(mix.encoder.get_packet_loss_perc().unwrap(), 0);
}

#[test]
fn the_encoder_takes_the_rate_of_the_quality_and_the_link() {
    let mut mix = Mixer::ungated();
    let rate = |mix: &mut Mixer| match mix.encoder.get_bitrate().unwrap() {
        opus::Bitrate::Bits(n) => n,
        other => panic!("{other:?}"),
    };
    assert_eq!(rate(&mut mix), 128_000);
    mix.link_tier(Quality::Poor);
    assert_eq!(rate(&mut mix), 32_000);
    // Another choice takes its own part of the same link.
    let mut r = super::devices::Routes::default();
    (r.tuning.opus, r.input_epoch) = (5, 1);
    mix.configure(&r).unwrap();
    assert_eq!(rate(&mut mix), 115_200);
    mix.link_tier(Quality::Good);
    assert_eq!((rate(&mut mix), mix.voice_rate()), (256_000, 256_000));
}

#[test]
fn a_noise_choice_reaches_the_capture_once_it_settles() {
    let mut mix = Mixer::new().unwrap();
    let mut r = super::devices::Routes::default();
    r.tuning.noise = Noise::Speex;
    mix.configure(&r).unwrap();
    // A call starts with the mode already chosen.
    assert_eq!((mix.noise, mix.pending), (Noise::Speex, None));
    // A later choice waits; going back to the running mode drops the wait.
    r.tuning.noise = Noise::Rnnoise;
    mix.configure(&r).unwrap();
    assert!(mix.noise == Noise::Speex && matches!(mix.pending, Some((Noise::Rnnoise, _))));
    r.tuning.noise = Noise::Speex;
    mix.configure(&r).unwrap();
    assert_eq!((mix.noise, mix.pending), (Noise::Speex, None));
    // Other settings pass straight through while a choice waits.
    r.tuning.noise = Noise::Off;
    r.tuning.input_gain_db = 6;
    mix.configure(&r).unwrap();
    assert!(mix.noise == Noise::Speex && mix.tuning.input_gain_db == 6);
    // Once it has stayed chosen for the settle time, the next frame takes it.
    let since = Instant::now().checked_sub(NOISE_SETTLE).unwrap();
    mix.pending = Some((Noise::Off, since));
    mix.encode_frame(&mut [0.; N], None, Instant::now());
    assert_eq!((mix.noise, mix.pending), (Noise::Off, None));
}

#[test]
fn a_reopened_microphone_carries_the_chain_on() {
    let mut mix = Mixer::new().unwrap();
    let mut r = super::devices::Routes::default();
    r.tuning.noise = Noise::Speex;
    // Without the gate, which would shut on this steady tone.
    r.tuning.input_gate = false;
    mix.configure(&r).unwrap();
    // What the chain makes of the frames with the microphone never closed.
    let mut straight = processing::Capture::new(mix.capture_tuning(), false);
    let mut same = |mix: &mut Mixer, i: usize| {
        let mut a: [f32; N] = std::array::from_fn(|j| ((i * N + j) as f32 * 0.05).sin() * 0.3);
        let mut b = a;
        mix.capture.process(&mut a, None).unwrap();
        straight.process(&mut b, None).unwrap();
        a.iter().zip(&b).all(|(x, y)| x.to_bits() == y.to_bits())
    };
    assert!((0..3).all(|i| same(&mut mix, i)));
    // Unmuting reopens the same microphone.
    r.input_epoch += 1;
    mix.configure(&r).unwrap();
    assert!((3..6).all(|i| same(&mut mix, i)));
    // Another microphone starts afresh.
    r.selected[0] = Some("USB".into());
    mix.configure(&r).unwrap();
    assert!(!same(&mut mix, 6));
}

#[test]
fn a_microphone_shut_a_while_lets_out_nothing_from_before() {
    let mut mix = Mixer::new().unwrap();
    let mut r = super::devices::Routes::default();
    (r.tuning.noise, r.tuning.echo_cancellation) = (Noise::Off, false);
    mix.configure(&r).unwrap();
    let mut sent = 0;
    for chunk in processing::room_then_voice(40, 20).as_chunks::<N>().0 {
        let mut pcm = *chunk;
        let sends = mix.encode_frame(&mut pcm, None, Instant::now());
        sent += usize::from(sends.is_some());
    }
    assert!(sent > 0 && mix.speaking);
    // Muted mid-word for a second, then open on silence: the gate's
    // lookahead holds nothing of the word.
    mix.heard = Instant::now().checked_sub(Duration::from_secs(1));
    let at = Instant::now();
    assert!(mix.encode_frame(&mut [0.; N], None, at).is_none() && !mix.speaking);
}

/// Reads `pcm` as the call does, a frame at a time, with the talk key in
/// `held` for each: what goes out of it.
#[cfg(test)]
fn sent_of(mix: &mut Mixer, pcm: &[f32], held: impl Fn(usize) -> Option<bool>) -> Vec<Spoken> {
    let (mut mic, mut frames) = ring::ring(48_000);
    let start = Instant::now();
    let mut sent = vec![];
    for (i, frame) in pcm.as_chunks::<N>().0.iter().enumerate() {
        mic.write(frame);
        sent.extend(mix.encode(
            &mut frames,
            usize::MAX,
            held(i),
            start + i as u32 * FRAME_TIME,
        ));
    }
    sent
}
/// The loudest sample a listener gets of `packets`.
#[cfg(test)]
fn loudest<'a>(packets: impl Iterator<Item = &'a Vec<u8>>) -> f32 {
    let mut decoder = opus::Decoder::new(48_000, opus::Channels::Mono).unwrap();
    let mut out = [0.; N];
    packets.fold(0., |most, packet| {
        decoder.decode_float(packet, &mut out, false).unwrap();
        out.iter().fold(most, |most, x| most.max(x.abs()))
    })
}
#[cfg(test)]
pub(super) fn talking(ptt: bool) -> Mixer {
    let mut mix = Mixer::new().unwrap();
    let mut r = super::devices::Routes::default();
    (r.ptt, r.tuning.noise, r.tuning.echo_cancellation) = (ptt, Noise::Off, false);
    mix.configure(&r).unwrap();
    mix
}

#[test]
fn a_microphone_behind_a_shut_gate_sends_silence_of_its_own() {
    let every = STILL.as_millis() as usize / 20;
    let pattern = |sent: &[Spoken], until: usize| {
        for (i, spoken) in sent[..until].iter().enumerate() {
            assert_eq!(spoken.time, (i * N) as u64);
            assert_eq!(spoken.packet.is_some(), i % every == 0, "frame {i}");
        }
        loudest(sent[..until].iter().filter_map(|s| s.packet.as_ref()))
    };
    // The key is up and the microphone hears a loud tone: not a trace of it
    // goes out, and the seat is quiet for a second longer than it talks.
    let tone: Vec<f32> = (0..100 * N)
        .map(|j| (j as f32 * 0.05).sin() * 0.5)
        .collect();
    let sent = sent_of(&mut talking(true), &tone, |_| Some(false));
    assert!(pattern(&sent, 100) < 1e-4);
    // Voice activity: the room is held back, then the voice opens the gate
    // and has every frame's place from there on, silence or not before it.
    let mut mix = talking(false);
    let sent = sent_of(&mut mix, &processing::room_then_voice(120, 90), |_| None);
    assert!(pattern(&sent, 90) < 1e-4 && mix.speaking);
    let voice = sent[90..].iter().position(|s| s.packet.is_some()).unwrap();
    assert!(voice < 10 && sent[90 + voice..].iter().all(|s| s.packet.is_some()));
    assert!(loudest(sent[90..].iter().filter_map(|s| s.packet.as_ref())) > 0.05);
    assert!(
        sent.iter()
            .enumerate()
            .all(|(i, s)| s.time == (i * N) as u64)
    );
}

#[test]
fn a_voice_starts_no_later_and_no_quieter_after_sent_silence() {
    // The microphone hears a tone all along; the key goes down at `press`.
    let tone: Vec<f32> = (0..110 * N)
        .map(|j| (j as f32 * 0.05).sin() * 0.5)
        .collect();
    let heard = |press: usize, still: bool| {
        let sent = sent_of(&mut talking(true), &tone, |i| Some(i >= press));
        let mut listener = Mixer::new().unwrap();
        let start = Instant::now();
        let (mut out, mut seq) = (vec![], 0);
        for (i, spoken) in sent.into_iter().enumerate() {
            let now = start + i as u32 * FRAME_TIME;
            if let Some(payload) = spoken.packet.filter(|_| still || i >= press) {
                let packet = Packet {
                    seq,
                    time: spoken.time,
                    arrival: now,
                    payload,
                };
                seq += 1;
                listener.push("mic", packet, Default::default(), false);
            }
            out.extend(listener.mix_once(now));
        }
        let stats = match &listener.peers["mic"].waiting {
            Waiting::Voice(jitter) => jitter.stats,
            Waiting::Shared(_) => panic!("a voice"),
        };
        assert_eq!((stats.late, stats.dropped, stats.resets), (0, 0, 0));
        let onset = out.iter().position(|x| x.abs() > 0.02).unwrap();
        assert!(onset >= press * N);
        // The first 300 ms after the press, by the clock on the wall.
        let first = &out[press * N..(press + 15) * N];
        (onset, first.iter().map(|x| x * x).sum::<f32>())
    };
    let every = STILL.as_millis() as usize / 20;
    let worse = (60..60 + every)
        .map(|press| (press, heard(press, false), heard(press, true)))
        .filter(|(_, (plain, loud), (onset, power))| *onset > plain + N / 4 || *power < loud * 0.9)
        .collect::<Vec<_>>();
    assert!(
        worse.is_empty(),
        "press, onset and power without and with it: {worse:?}"
    );
}

#[test]
fn an_open_microphone_that_gives_nothing_keeps_the_clock() {
    let mut mix = Mixer::ungated();
    let (mut mic, mut frames) = ring::ring(48_000);
    let start = Instant::now();
    let at = |ms| start + Duration::from_millis(ms);
    // Its device is still opening: silence at once, then in its own time.
    let spoken = mix.idle(start).unwrap();
    assert!(spoken.time == 0 && loudest(spoken.packet.iter()) < 1e-4);
    assert!(mix.idle(at(20)).is_none() && mix.idle(at(380)).is_none());
    assert_eq!(mix.idle(at(400)).unwrap().time, 400 * 48);
    // The first frame it gives has the time it was recorded at, soon as it
    // comes after that, and the next follows on.
    for (ms, time) in [(550, 550 * 48), (570, 570 * 48)] {
        mic.write(&[0.; N]);
        let spoken = mix.encode(&mut frames, usize::MAX, None, at(ms));
        assert!(spoken.len() == 1 && spoken[0].time == time && spoken[0].packet.is_some());
    }
    // While it gives frames their own silence stands in; once it is gone
    // the seat goes on.
    assert!(mix.idle(at(770)).is_none() && mix.idle(at(960)).is_none());
    assert_eq!(mix.idle(at(970)).unwrap().time, 970 * 48);
}

#[test]
#[ignore = "run in release mode to measure silent 20 ms frames without audio devices"]
fn bench_silent_voice() {
    use std::hint::black_box;
    for streams in [1, 4, 8] {
        let mut mix = Mixer::ungated();
        let mut times = Vec::new();
        let mids = (0..streams).map(|i| i.to_string()).collect::<Vec<_>>();
        let start = Instant::now();
        for i in 0..550u32 {
            let now = start + i * FRAME_TIME;
            let clock = Instant::now();
            let payload = mix.encode_frame(&mut [0.; N], None, now).unwrap();
            for mid in &mids {
                let arrived = packet(i.into(), now, black_box(payload.clone()));
                mix.push(mid, arrived, Default::default(), false);
            }
            black_box(mix.mix_once(now));
            let elapsed = clock.elapsed().as_nanos();
            if i >= 50 {
                times.push(elapsed)
            }
        }
        times.sort_unstable();
        println!(
            "Opus mono 48 kHz, silent 20 ms, 1 encode + {streams} decode + mix, n=500 p50={} p95={} p99={} ns",
            times[249], times[474], times[494]
        );
    }
}
