//! The call's own sounds, as the web's `systemFx.ts` and `useVoiceFx.ts`:
//! your joining and leaving, someone coming or going, a screen share starting
//! or ending, the microphone and sound toggles, and a message arriving while
//! the call is up. In a call they go through
//! the call's mixer, after its output level as the web's clips ignore the
//! voice volume, so the chosen speaker plays them and echo cancellation hears
//! them. Your own leave comes after the call, on a short local stream.
use super::{
    Duration, HashMap, Instant,
    audio::{
        N,
        sound::Pair,
        tap::{self, Taps},
    },
};
use std::{collections::HashSet, sync::OnceLock};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fx {
    Join,
    Leave,
    Mute,
    Unmute,
    Stream,
    /// A message's sound, as the web's `notification`.
    Notification,
}
const ALL: [Fx; 6] = [
    Fx::Join,
    Fx::Leave,
    Fx::Mute,
    Fx::Unmute,
    Fx::Stream,
    Fx::Notification,
];
/// How long an arrival's own clip keeps the shared chime quiet, as the web's
/// `ANNOUNCEMENT_WINDOW_MS`.
pub(super) const ANNOUNCEMENT: Duration = Duration::from_secs(20);
/// How long a new face in the room waits for a clip of its own. The hub
/// seats the person and sends their clip right after; the web waits for the
/// media link instead, which takes about as long.
pub(super) const GRACE: Duration = Duration::from_millis(1000);

impl Fx {
    /// The web's file and its standard level.
    fn file(self) -> (&'static [u8], f32) {
        match self {
            Fx::Join => (
                include_bytes!("../../../../../web/public/sounds/join-effect.wav"),
                0.8,
            ),
            Fx::Leave => (
                include_bytes!("../../../../../web/public/sounds/leave-effect.wav"),
                0.8,
            ),
            Fx::Mute => (
                include_bytes!("../../../../../web/public/sounds/mute.wav"),
                0.5,
            ),
            Fx::Unmute => (
                include_bytes!("../../../../../web/public/sounds/unmute.wav"),
                0.5,
            ),
            Fx::Stream => (
                include_bytes!("../../../../../web/public/sounds/stream.wav"),
                0.8,
            ),
            Fx::Notification => (
                include_bytes!("../../../../../web/public/sounds/notification.wav"),
                0.8,
            ),
        }
    }
    /// The clip as mono 48 kHz samples at its level, decoded on first use.
    pub(super) fn samples(self) -> &'static [f32] {
        static CLIPS: [OnceLock<Vec<f32>>; ALL.len()] = [const { OnceLock::new() }; ALL.len()];
        CLIPS[self as usize].get_or_init(|| {
            let (bytes, level) = self.file();
            wav(bytes).into_iter().map(|s| s * level).collect()
        })
    }
}
/// The web's incoming-call ring, one two-second turn at its level.
pub(super) fn ring() -> &'static [f32] {
    static RING: OnceLock<Vec<f32>> = OnceLock::new();
    RING.get_or_init(|| {
        let bytes = include_bytes!("../../../../../web/public/sounds/calling.wav");
        wav(bytes).into_iter().map(|s| s * 0.72).collect()
    })
}
/// 16-bit PCM at 48 kHz from a RIFF file, its channels folded to one. Anything
/// else gives silence: the sound is optional, as on the web.
fn wav(bytes: &[u8]) -> Vec<f32> {
    let (mut at, mut channels, mut pcm) = (12, 0usize, None);
    if bytes.get(..4) != Some(b"RIFF") || bytes.get(8..12) != Some(b"WAVE") {
        return vec![];
    }
    while let Some(head) = bytes.get(at..at + 8) {
        let size = u32::from_le_bytes(head[4..8].try_into().unwrap()) as usize;
        let body = &bytes[at + 8..(at + 8 + size).min(bytes.len())];
        match &head[..4] {
            b"fmt " if body.len() >= 16 => {
                let field = |i: usize| u16::from_le_bytes([body[i], body[i + 1]]);
                let rate = u32::from_le_bytes(body[4..8].try_into().unwrap());
                if field(0) != 1 || field(14) != 16 || rate != 48_000 {
                    return vec![];
                }
                channels = field(2) as usize;
            }
            b"data" => pcm = Some(body),
            _ => {}
        }
        at += 8 + size + size % 2;
    }
    let Some(pcm) = pcm.filter(|_| channels > 0) else {
        return vec![];
    };
    pcm.chunks_exact(2 * channels)
        .map(|frame| {
            frame
                .as_chunks::<2>()
                .0
                .iter()
                .map(|s| f32::from(i16::from_le_bytes(*s)) / 32768.)
                .sum::<f32>()
                / channels as f32
        })
        .collect()
}

/// The clips under way in a call, one of each at most: a clip played again
/// starts over, which keeps quick toggles crisp. Beside them it plays the
/// taps: whatever plays in a message, and an activity's game.
pub(super) struct Player {
    at: [Option<usize>; ALL.len()],
    taps: &'static Taps,
    /// Held once the call's speaker is open: from then on the call, not
    /// the shared speaker, plays the taps, and only one of them takes.
    draining: Option<tap::Draining>,
}
impl Default for Player {
    fn default() -> Self {
        Self::on(tap::shared())
    }
}
impl Player {
    /// A player beside these taps; the call's are the app's.
    pub fn on(taps: &'static Taps) -> Self {
        Self {
            at: Default::default(),
            taps,
            draining: None,
        }
    }
    /// The call's speaker is open: the taps play in the call's mix from now
    /// on, and the shared speaker stands aside.
    pub fn take_taps(&mut self) {
        if self.draining.is_none() {
            self.draining = Some(self.taps.draining());
        }
    }
    pub fn play(&mut self, fx: Fx) {
        self.at[fx as usize] = Some(0)
    }
    /// A clip is under way or a tap has sound waiting: deafened, the call
    /// still plays them, as the web's sounds and frames ignore deafening.
    pub fn active(&self) -> bool {
        self.at.iter().any(Option::is_some) || self.taps.sounding()
    }
    /// Adds the next 20 ms of every clip under way and, once taken, of
    /// every tap; false when none was heard.
    pub fn mix(&mut self, frame: &mut [Pair; N]) -> bool {
        let mut sounding = self.draining.is_some() && self.taps.mix(frame);
        for (fx, at) in ALL.iter().zip(&mut self.at) {
            let Some(start) = *at else { continue };
            let clip = fx.samples();
            let end = (start + N).min(clip.len());
            for (pair, s) in frame.iter_mut().zip(&clip[start.min(end)..end]) {
                pair[0] += s;
                pair[1] += s;
            }
            sounding = true;
            *at = (end < clip.len()).then_some(end);
        }
        sounding
    }
}

/// What the call's sounds follow, as the web's `useVoiceFx`: confirmed state,
/// not clicks, so remote changes count too and a failed join is never
/// announced. An arrival somebody chose a clip for is announced by that clip
/// instead of the chime. Arrivals and departures obey the join and leave
/// sounds preference; a share's sounds do not.
#[derive(Default)]
pub(super) struct Watch {
    me: String,
    /// The others in the room; nothing until the call is up.
    peers: Option<HashSet<String>>,
    shares: HashSet<String>,
    /// New faces waiting for their own clip, and until when.
    pending: Vec<(String, Instant)>,
    /// Who arrived with a clip of their own, and until when that holds.
    announced: HashMap<String, Instant>,
}
impl Watch {
    pub fn new(me: &str) -> Self {
        Self {
            me: me.into(),
            ..Default::default()
        }
    }
    /// A `JoinSoundPlayed` for `user`. With arrivals off nothing is kept,
    /// as the web forgets every announcement then.
    pub fn announce(&mut self, user: String, now: Instant, arrivals: bool) {
        if !arrivals {
            self.announced.clear();
        } else if self.announced.len() < 256 {
            self.announced.insert(user, now + ANNOUNCEMENT);
        }
    }
    /// Asking consumes the answer, so each arrival is asked about once.
    fn had_clip(&mut self, user: &str, now: Instant) -> bool {
        self.announced.remove(user).is_some_and(|until| until > now)
    }
    /// The call is up: your own arrival, unless your clip greeted the room.
    pub fn connected(&mut self, now: Instant, arrivals: bool) -> Option<Fx> {
        let me = std::mem::take(&mut self.me);
        let chime = arrivals && !self.had_clip(&me, now);
        self.me = me;
        chime.then_some(Fx::Join)
    }
    /// Who is in the room now. The first list is the room you walked into;
    /// later ones bring departures at once and arrivals after their wait.
    pub fn roster<'a>(
        &mut self,
        ids: impl Iterator<Item = &'a str>,
        now: Instant,
        arrivals: bool,
    ) -> Option<Fx> {
        let next: HashSet<String> = ids.filter(|id| *id != self.me).map(str::to_owned).collect();
        let before = self.peers.replace(next)?;
        let next = self.peers.as_ref().unwrap();
        let mut departed = false;
        for id in before.difference(next) {
            // Somebody still waiting for their chime leaves without either sound.
            match self.pending.iter().position(|(p, _)| p == id) {
                Some(i) => {
                    self.pending.remove(i);
                }
                None => departed = true,
            }
        }
        for id in next.difference(&before) {
            self.pending.push((id.clone(), now + GRACE));
        }
        (departed && arrivals).then_some(Fx::Leave)
    }
    /// Arrivals whose wait is over: one chime for all of those that came
    /// without a clip of their own, none for those whose clip played.
    pub fn tick(&mut self, now: Instant, arrivals: bool) -> Option<Fx> {
        if self.pending.is_empty() {
            return None;
        }
        let mut chime = false;
        let pending = std::mem::take(&mut self.pending);
        for (id, due) in pending {
            if self.announced.get(&id).is_some_and(|until| *until > now) {
                self.announced.remove(&id);
            } else if due <= now {
                chime |= !self.had_clip(&id, now);
            } else {
                self.pending.push((id, due));
            }
        }
        (chime && arrivals).then_some(Fx::Join)
    }
    /// The screens shared in the call, each a concrete stream. One sound per
    /// change, however many screens it brings or takes.
    pub fn shares(&mut self, keys: HashSet<String>) -> Option<Fx> {
        let before = std::mem::replace(&mut self.shares, keys);
        if self.shares.difference(&before).next().is_some() {
            Some(Fx::Stream)
        } else if before.difference(&self.shares).next().is_some() {
            Some(Fx::Leave)
        } else {
            None
        }
    }
}

/// The screens in the call as the web's `shareSourcesOf` keys them: your own
/// while it is out, and each one another member shares.
pub(super) fn shares(sources: &[super::Track], own: bool) -> HashSet<String> {
    sources
        .iter()
        .filter(|t| t.source == super::Source::Screen)
        .map(|t| format!("{}:{}", t.user, t.stream))
        .chain(own.then(|| "local".to_owned()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ids<'a>(list: &'a [&'static str]) -> impl Iterator<Item = &'static str> + 'a {
        list.iter().copied()
    }
    #[test]
    fn web_clips_decode_to_mono_at_their_level() {
        for fx in ALL {
            let clip = fx.samples();
            // The web's files run from a quarter second to three seconds.
            assert!((12_000..=150_000).contains(&clip.len()), "{fx:?}");
            let peak = clip.iter().fold(0f32, |m, s| m.max(s.abs()));
            assert!(peak > 0.01 && peak <= fx.file().1 + 1e-3, "{fx:?} {peak}");
        }
        assert!(wav(b"RIFF\0\0\0\0WAVEdata").is_empty());
        // The ring is two seconds a turn at the web's 0.72.
        let peak = ring().iter().fold(0f32, |m, s| m.max(s.abs()));
        assert!(ring().len() == 96_000 && peak > 0.01 && peak <= 0.721);
    }
    #[test]
    fn a_call_waits_for_its_speaker_to_play_its_sounds_and_take_the_taps() {
        use crate::voice::audio::{
            Mixer,
            tap::{Kind, Taps},
        };
        let taps = Taps::testing();
        let tap = taps.open(Kind::Media);
        tap.queue().lock().unwrap().extend([[0.25, 0.125]; N * 10]);
        let mut sounds = Player::on(taps);
        sounds.play(Fx::Join);
        let mut mixer = Mixer::new().unwrap();
        let start = Instant::now();
        // The speaker opens: the voices go on in time, the chime waits and
        // the taps stay with the shared speaker.
        for ms in [0, 40, 100] {
            let now = start + Duration::from_millis(ms);
            mixer.play(
                None,
                true,
                &mut Default::default(),
                &mut sounds,
                now,
                |_| {},
            );
        }
        assert_eq!(sounds.at[Fx::Join as usize], Some(0));
        assert_eq!(tap.queued(), Duration::from_millis(200));
        // Open, the chime starts whole and the call takes the taps.
        sounds.take_taps();
        let mut frame = [[0.; 2]; N];
        sounds.mix(&mut frame);
        let chime = &Fx::Join.samples()[..N];
        assert!(frame.iter().zip(chime).all(|([l, r], c)| {
            (l - (c + 0.25)).abs() < 1e-6 && (r - (c + 0.125)).abs() < 1e-6
        }));
        assert_eq!(tap.queued(), Duration::from_millis(180));
        // One that will not open lets them go, as before.
        let now = start + Duration::from_millis(200);
        mixer.play(
            None,
            false,
            &mut Default::default(),
            &mut sounds,
            now,
            |_| {},
        );
        assert_eq!(sounds.at[Fx::Join as usize], Some(6 * N));
    }
    #[test]
    fn a_clip_played_again_starts_over_and_each_plays_once() {
        let mut p = Player::default();
        let mut frame = [[0.; 2]; N];
        assert!(!p.mix(&mut frame) && !p.active());
        p.play(Fx::Mute);
        p.mix(&mut frame);
        p.play(Fx::Mute);
        assert_eq!(p.at[Fx::Mute as usize], Some(0));
        let frames = Fx::Mute.samples().len().div_ceil(N);
        for _ in 0..frames {
            assert!(p.mix(&mut [[0.; 2]; N]));
        }
        assert!(!p.active() && !p.mix(&mut frame));
    }
    #[test]
    fn one_sound_per_arrival_as_on_the_web() {
        let t = Instant::now();
        let mut w = Watch::new("me");
        // Your own clip greeted the room before the call was up: no chime.
        w.announce("me".into(), t, true);
        assert_eq!(w.connected(t, true), None);
        assert_eq!(w.connected(t, true), Some(Fx::Join));
        // The room you walk into is no arrival.
        assert_eq!(w.roster(ids(&["me", "ala"]), t, true), None);
        assert_eq!(w.tick(t + GRACE, true), None);
        // Two walk in together, one with a clip: the other still gets one chime.
        assert_eq!(w.roster(ids(&["me", "ala", "bo", "cy"]), t, true), None);
        assert_eq!(w.tick(t, true), None);
        w.announce("bo".into(), t, true);
        assert_eq!(w.tick(t + GRACE / 2, true), None);
        assert_eq!(w.tick(t + GRACE, true), Some(Fx::Join));
        assert_eq!(w.tick(t + GRACE * 2, true), None);
        // A clip only counts within its window.
        w.announce("dee".into(), t, true);
        let later = t + ANNOUNCEMENT;
        w.roster(ids(&["me", "ala", "bo", "cy", "dee"]), later, true);
        assert_eq!(w.tick(later + GRACE, true), Some(Fx::Join));
        // Leaving plays once; leaving before the chime plays nothing.
        assert_eq!(
            w.roster(ids(&["me", "ala", "dee"]), later, true),
            Some(Fx::Leave)
        );
        w.roster(ids(&["me", "ala", "dee", "eve"]), later, true);
        assert_eq!(w.roster(ids(&["me", "ala", "dee"]), later, true), None);
        assert_eq!(w.tick(later + GRACE, true), None);
        // With arrivals off neither plays, and clips are forgotten.
        assert_eq!(w.roster(ids(&["me"]), later, false), None);
        w.announce("fay".into(), later, false);
        assert!(w.announced.is_empty());
        w.roster(ids(&["me", "fay"]), later, false);
        assert_eq!(w.tick(later + GRACE, false), None);
    }
    #[test]
    fn shares_sound_once_per_change_whatever_arrivals_say() {
        let mut w = Watch::new("me");
        let set = |keys: &[&str]| keys.iter().map(|k| k.to_string()).collect();
        assert_eq!(w.shares(set(&["a", "b"])), Some(Fx::Stream));
        assert_eq!(w.shares(set(&["a", "b"])), None);
        // A new screen as another ends: the start wins.
        assert_eq!(w.shares(set(&["a", "c"])), Some(Fx::Stream));
        assert_eq!(w.shares(set(&[])), Some(Fx::Leave));
        // Cameras are no share; your own screen and each remote one are.
        let track = |user: &str, source| super::super::Track {
            user: user.into(),
            stream: "s".into(),
            source,
            mid: String::new(),
        };
        use super::super::Source::{Camera, Screen};
        let tracks = [track("a", Camera), track("a", Screen), track("b", Screen)];
        assert_eq!(shares(&tracks, false), set(&["a:s", "b:s"]));
        assert_eq!(shares(&tracks[..1], true), set(&["local"]));
    }
}
