//! What the log gets of a call: when it began and ended, each turn its
//! connection took, its devices, and what it sent and received in numbers.
//! Never who is in it or where it is.
use super::{
    Update,
    devices::{DeviceKind, Fallback},
    link::{Link, Quality},
    video::{Source, profile::Profile},
};
use crate::journal;
use std::{
    fmt::Display,
    net::SocketAddr,
    time::{Duration, Instant},
};
use str0m::{net::Protocol, stats::PeerStats};

/// Kinds of lines, each with places of its own in the log.
const CALLS: &str = "calls";
const CONNECTION: &str = "turns of a call's connection";
const DEVICES: &str = "sound devices";
const VIDEO: &str = "cameras and shared screens";

type Line = (&'static str, String);

/// Follows the call of a controller.
#[derive(Debug, Default)]
pub(super) struct Told {
    call: Option<Call>,
}

#[derive(Debug)]
struct Call {
    generation: u64,
    since: Instant,
    up: bool,
    link: Link,
    tier: Quality,
    trip: Mean,
    lost: Mean,
}

/// The mean and the worst of a reading.
#[derive(Debug, Default, Clone, Copy)]
struct Mean {
    sum: f64,
    count: u32,
    worst: f32,
}

impl Mean {
    fn add(&mut self, reading: f32) {
        self.sum += f64::from(reading);
        self.count += 1;
        self.worst = self.worst.max(reading);
    }
    /// Both, each times `by` and with `unit`.
    fn told(self, by: f32, unit: &str) -> String {
        if self.count == 0 {
            return "unknown".into();
        }
        let mean = (self.sum / f64::from(self.count)) as f32 * by;
        format!("{mean:.1}{unit}, at worst {:.1}{unit}", self.worst * by)
    }
}

fn seconds(since: Instant, now: Instant) -> String {
    let passed = now.saturating_duration_since(since).as_secs_f32();
    format!("{passed:.1} s")
}

impl Told {
    /// The controller's seat now: its number, and what kind of call it is.
    pub fn seat(&mut self, seat: Option<(u64, &'static str)>) {
        log(self.seated(seat, Instant::now()))
    }
    pub fn hear(&mut self, update: &Update) {
        log(self.heard(update, Instant::now()))
    }

    fn seated(&mut self, seat: Option<(u64, &'static str)>, now: Instant) -> Vec<Line> {
        let mut lines = Vec::new();
        let same = |call: &Call| Some(call.generation) == seat.map(|(generation, _)| generation);
        if let Some(call) = self.call.take_if(|call| !same(call)) {
            let text = format!(
                "call: over after {}{}; round trip {}; lost on the way out {}",
                seconds(call.since, now),
                if call.up { "" } else { ", never connected" },
                call.trip.told(1., " ms"),
                call.lost.told(100., "%")
            );
            lines.push((CALLS, text));
        }
        if self.call.is_none()
            && let Some((generation, kind)) = seat
        {
            lines.push((CALLS, format!("call: joining {kind}")));
            self.call = Some(Call {
                generation,
                since: now,
                up: false,
                link: Link::default(),
                tier: Quality::Unknown,
                trip: Mean::default(),
                lost: Mean::default(),
            });
        }
        lines
    }

    fn heard(&mut self, update: &Update, now: Instant) -> Option<Line> {
        use Update::*;
        let call = self.call.as_mut()?;
        let ours = |generation: &u64| *generation == call.generation;
        let turn = |text: &str| Some((CONNECTION, format!("call: {text}")));
        let video = |text: String| Some((VIDEO, format!("call: {text}")));
        match update {
            Connected(g) if ours(g) => {
                let again = std::mem::replace(&mut call.up, true);
                let after = if again {
                    "media connected again".into()
                } else {
                    format!("media connected after {}", seconds(call.since, now))
                };
                turn(&after)
            }
            Reconnecting(g, true) if ours(g) => turn("lost the hub, asks for its seat again"),
            Reconnecting(g, false) if ours(g) => turn("has its seat again"),
            RejoinFailed(g) if ours(g) => turn("the hub refused the seat"),
            SignalFailed(g) if ours(g) => turn("the hub passes nothing on"),
            MediaLost(g) if ours(g) => turn("gave up on the media server"),
            Unsteady(g, true) if ours(g) => turn("the media connection broke"),
            Unsteady(g, false) if ours(g) => turn("the media connection works"),
            Unheard(g, true) if ours(g) => turn("somebody's sound does not arrive"),
            Unheard(g, false) if ours(g) => turn("everybody's sound arrives"),
            Moved(g, _) if ours(g) => turn("moved to another room"),
            Encrypted(g) if ours(g) => turn("goes on encrypted"),
            Failed(g, why) if ours(g) => turn(&format!("failed: {why}")),
            Link(g, trip, lost) if ours(g) => {
                if let Some(trip) = trip {
                    call.trip.add(*trip as f32)
                }
                call.lost.add(*lost);
                call.link.observe(*trip, *lost);
                let tier = call.link.confirmed();
                let before = std::mem::replace(&mut call.tier, tier);
                let (trip, lost) = call.link.reading()?;
                let how = match (before, tier) {
                    (Quality::Poor, Quality::Good | Quality::Fair) => "is no longer poor",
                    (before, Quality::Poor) if before != Quality::Poor => "is poor",
                    _ => return None,
                };
                let lost = lost * 100.;
                turn(&format!(
                    "the link {how}: round trip {trip:.0} ms, {lost:.1}% lost on the way out"
                ))
            }
            Device(g, kind, change) if ours(g) => {
                let kind = match kind {
                    DeviceKind::Microphone => "microphone",
                    DeviceKind::Speaker => "speaker",
                    DeviceKind::Camera => "camera",
                };
                let change = match change {
                    Fallback::Switched => "the chosen one is gone, the system's took its place",
                    Fallback::Kept { .. } => "another did not open, the one before goes on",
                    Fallback::Unavailable => "none opens",
                    Fallback::Denied => "the system keeps it from the app",
                    Fallback::Late => "has yet to open, the call goes on without it",
                    Fallback::Back => "works again",
                    Fallback::Forgotten => "the chosen one is gone while not in use",
                };
                Some((DEVICES, format!("call: {kind}: {change}")))
            }
            CameraOpen(g, _) if ours(g) => video("camera opened".into()),
            CameraChanged(g, _, Ok(())) if ours(g) => video("another camera opened".into()),
            CameraChanged(g, _, Err(why)) if ours(g) => {
                video(format!("another camera did not open: {why}"))
            }
            VideoError(g, _, source, why) if ours(g) => {
                video(format!("{} failed: {why}", source.name()))
            }
            VideoEnded(g, _, source) if ours(g) => {
                video(format!("{} ended by the system", source.name()))
            }
            _ => None,
        }
    }
}

fn log(lines: impl IntoIterator<Item = Line>) {
    for (kind, text) in lines {
        journal::tell(kind, text)
    }
}

/// A device the app asks for: which of the two, and whether by name. Its name
/// is left out, as it may hold a person's.
#[derive(Debug, Clone, Copy)]
pub(super) struct Asked {
    pub input: bool,
    pub chosen: bool,
}

impl Asked {
    /// It is open: through what, and in which form.
    pub fn opened(self, way: &str, rate: u32, channels: usize, format: impl Display) {
        journal::fact(journal::Fact::Sound, way);
        let form = format!("{rate} Hz, {channels} channels, {format}");
        journal::tell(
            "opened sound devices",
            format!("{self} opens through {way}: {form}"),
        )
    }
    /// It did not open, in the system's own words.
    pub fn failed(self, way: &str, why: &str) {
        self.trouble(&format!("does not open through {way}: {why}"))
    }
    /// The system was asked for it and has not answered yet.
    pub fn slow(self, after: Duration) {
        self.trouble(&format!("has not opened for {} s", after.as_secs()))
    }
    /// It was open, and its stream ended by itself.
    pub fn broke(self, why: &str) {
        self.trouble(&format!("broke off: {why}"))
    }
    fn trouble(self, what: &str) {
        journal::tell("sound device errors", format!("{self} {what}"))
    }
}

impl Display for Asked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let whose = if self.chosen { "chosen" } else { "system's" };
        let what = if self.input { "microphone" } else { "speaker" };
        write!(f, "the {whose} {what}")
    }
}

/// The speaker had played all it was given before more came. `keeper`, on
/// whose side it was short, has this much in hand from now on.
pub(super) fn ran_out(keeper: &str, ms: impl Display) {
    let text = format!("speaker: ran out of sound, {keeper} keeps {ms} ms in hand from now on");
    journal::tell("speakers that ran out of sound", text)
}

/// What becomes of the sound server's connection.
#[cfg(target_os = "linux")]
pub(super) fn server(what: &str) {
    journal::tell("turns of the sound server", format!("sound server: {what}"))
}

/// An encoder starts for one layer of a camera or a shared screen.
pub(super) fn encodes(source: Source, codec: impl std::fmt::Debug, size: (u32, u32), p: Profile) {
    let text = format!(
        "{} is encoded as {codec:?} by FFmpeg, {}x{} at {} a second, {} kbit/s",
        source.name(),
        size.0,
        size.1,
        p.fps,
        p.bitrate / 1000
    );
    journal::tell("video encoders", text)
}

/// What one call's media came to, told once the call lets go of it.
#[derive(Default)]
pub(super) struct Media {
    way: Option<&'static str>,
    since: Option<(Instant, Instant)>,
    /// Bytes sent and received, and what the current session counted last.
    bytes: [u64; 2],
    counted: [u64; 2],
    /// What was lost on the way out and on the way here.
    lost: [Mean; 2],
    /// What the media server's side has room for, in kbit/s.
    room: Mean,
    delay: Mean,
}

impl Media {
    /// One of the connection's readings, of which there are four a second.
    /// `local` is the address the app itself sends from, and `delay` the
    /// longest that a sound waits here against jitter.
    pub fn add(&mut self, stats: &PeerStats, local: SocketAddr, delay: f32) {
        if let Some(way) = self.read(stats, local, delay) {
            journal::tell(CONNECTION, format!("call: media goes {way}"))
        }
    }
    fn read(&mut self, stats: &PeerStats, local: SocketAddr, delay: f32) -> Option<&'static str> {
        let now = stats.timestamp;
        self.since.get_or_insert((now, now)).1 = now;
        for (i, count) in [stats.peer_bytes_tx, stats.peer_bytes_rx]
            .into_iter()
            .enumerate()
        {
            // The next session of the same call counts from nothing.
            let before = std::mem::replace(&mut self.counted[i], count);
            self.bytes[i] += count.checked_sub(before).unwrap_or(count);
        }
        let lost = [stats.egress_loss_fraction, stats.ingress_loss_fraction];
        for (mean, lost) in self.lost.iter_mut().zip(lost) {
            if let Some(lost) = lost {
                mean.add(lost)
            }
        }
        if let Some(room) = stats.bwe_tx {
            self.room.add(room.as_u64() as f32 / 1000.)
        }
        self.delay.add(delay);
        let pair = stats.selected_candidate_pair.as_ref()?;
        let way = match pair.protocol {
            Protocol::Udp if pair.local.addr != local => "over a relay",
            Protocol::Udp => "over UDP",
            _ => "over TCP",
        };
        (self.way.replace(way) != Some(way)).then_some(way)
    }
    fn told(&self) -> Option<String> {
        let (start, end) = self.since?;
        let lasted = end.saturating_duration_since(start);
        let rate = |bytes: u64| match lasted {
            Duration::ZERO => 0,
            lasted => (bytes as f64 * 8. / 1000. / lasted.as_secs_f64()) as u64,
        };
        let [sent, received] = self.bytes.map(rate);
        let [out, here] = self.lost.map(|lost| lost.told(100., "%"));
        Some(format!(
            "call: media for {:.0} s: sent {sent} kbit/s, received {received} kbit/s; lost on the way out {out}, on the way here {here}; held against jitter {}; room to send {}",
            lasted.as_secs_f32(),
            self.delay.told(1., " ms"),
            self.room.told(1., " kbit/s")
        ))
    }
}

impl Drop for Media {
    fn drop(&mut self) {
        log(self.told().map(|text| (CALLS, text)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(lines: Vec<Line>) -> Vec<String> {
        lines.into_iter().map(|line| line.1).collect()
    }

    #[test]
    fn a_call_is_told_in_turns_and_numbers_and_never_by_name() {
        let start = Instant::now();
        let after = |ms| start + Duration::from_millis(ms);
        let mut told = Told::default();
        // No call, nothing to tell.
        assert!(told.heard(&Update::Connected(1), start).is_none());
        let room = Some((1, "a room"));
        assert_eq!(texts(told.seated(room, start)), ["call: joining a room"]);
        assert!(told.seated(room, start).is_empty());
        let mut hear = |update, ms| told.heard(&update, after(ms)).map(|line| line.1);
        assert_eq!(
            hear(Update::Connected(1), 800).unwrap(),
            "call: media connected after 0.8 s"
        );
        // Of another call, and what the log has no use for.
        assert!(hear(Update::Connected(7), 900).is_none());
        assert!(hear(Update::Speakers(1, vec!["planted".into()]), 900).is_none());
        let moved = hear(Update::Moved(1, "planted".into()), 1_000).unwrap();
        assert_eq!(moved, "call: moved to another room");
        assert_eq!(
            hear(
                Update::Device(1, DeviceKind::Speaker, Fallback::Switched),
                1_000
            )
            .unwrap(),
            "call: speaker: the chosen one is gone, the system's took its place"
        );
        // A good link says nothing, however long it lasts.
        for n in 0..100 {
            assert!(hear(Update::Link(1, Some(40), 0.), 1_000 + n).is_none());
        }
        // One that turned bad is told once, and once when it is over.
        let bad = |hear: &mut dyn FnMut(Update, u64) -> Option<String>, trip, lost| -> Vec<_> {
            (0..100)
                .filter_map(|n| hear(Update::Link(1, Some(trip), lost), 2_000 + n))
                .collect()
        };
        let turned = bad(&mut hear, 400, 0.2);
        assert_eq!(turned.len(), 1);
        assert_eq!(
            turned[0],
            "call: the link is poor: round trip 400 ms, 20.0% lost on the way out"
        );
        let turned = bad(&mut hear, 40, 0.);
        assert_eq!(turned.len(), 1);
        assert!(turned[0].starts_with("call: the link is no longer poor"));
        let lines = texts(told.seated(Some((2, "a private call")), after(61_000)));
        assert_eq!(
            lines,
            [
                "call: over after 61.0 s; round trip 160.0 ms, at worst 400.0 ms; lost on the way out 6.7%, at worst 20.0%",
                "call: joining a private call"
            ]
        );
        let lines = texts(told.seated(None, after(62_000)));
        assert_eq!(lines.len(), 1);
        assert!(lines[0].contains("after 1.0 s, never connected; round trip unknown"));
    }

    #[test]
    fn a_device_is_told_by_its_part_and_never_by_name() {
        let told = |input, chosen| Asked { input, chosen }.to_string();
        assert_eq!(told(true, true), "the chosen microphone");
        assert_eq!(told(false, false), "the system's speaker");
    }

    #[test]
    fn media_is_added_up_across_its_sessions() {
        let start = Instant::now();
        let mut media = Media::default();
        assert!(media.told().is_none());
        let local: SocketAddr = "10.0.0.2:4000".parse().unwrap();
        for (second, sent) in [(0, 0), (1, 5_000), (2, 1_000)] {
            let stats = PeerStats {
                peer_bytes_rx: 0,
                peer_bytes_tx: sent,
                bytes_rx: 0,
                bytes_tx: 0,
                timestamp: start + Duration::from_secs(second),
                bwe_tx: None,
                egress_loss_fraction: Some(0.1),
                ingress_loss_fraction: None,
                rtt: None,
                selected_candidate_pair: None,
            };
            assert!(media.read(&stats, local, 40.).is_none());
        }
        // 6000 bytes in two seconds.
        assert_eq!(
            media.told().unwrap(),
            "call: media for 2 s: sent 24 kbit/s, received 0 kbit/s; lost on the way out 10.0%, at worst 10.0%, on the way here unknown; held against jitter 40.0 ms, at worst 40.0 ms; room to send unknown"
        );
    }
}
