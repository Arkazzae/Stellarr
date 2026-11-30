//! A screen share that starts in a call where a receiver has heard only
//! voices so far, as a stream does that somebody turns on mid-conversation.
//!
//! Voices alone leave the receiver's estimate at a few hundred kbit/s whatever
//! its link carries, since little is sent to measure it by. The share then has
//! to be found room for: on a link that has it, the estimator probes, padding
//! shows the room and the picture comes; on a link that does not, the picture
//! stays held back and the voices are left alone.

mod common;

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use common::*;
use serde_json::Value;
use str0m::media::MediaKind;

const SECOND: Duration = Duration::from_secs(1);
const VOICE: u8 = 1;
const SHARE: u8 = 6;

/// A voice at the highest quality the client offers: 256 kbit/s of payload.
const STUDIO_VOICE: usize = 640;
/// The default screen share.
const SHARE_BPS: u64 = 2_500_000;
/// How long the share is watched, in steps of five seconds.
const WATCH: u64 = 60;

/// A link with delay, jitter and a little loss in bursts, as a home or
/// mobile connection has, and `kbps` of room.
fn wan(kbps: u64) -> LinkShape {
    LinkShape {
        jitter: Duration::from_millis(15),
        ..LinkShape::capped(kbps, 300)
    }
    .with_loss(BurstLoss::bursts(0.01, 3.0))
}

/// What receiver A's downlink stood at, and what of the share had reached it.
struct Sample {
    estimate_kbps: u64,
    padding_kbps: u64,
    held: usize,
    share_packets: usize,
    /// Datagrams the link's queue had no room for, since the share started.
    queue_drops: u64,
}

/// A call in which the share started late, as A saw it.
struct Outcome {
    /// The estimate when the share started, after a minute of voices.
    measured_before: bool,
    estimate_before_kbps: u64,
    /// Every five seconds from the start of the share.
    samples: Vec<Sample>,
    /// B's voice while the share was on: the share of it lost, and how late
    /// the slowest twentieth of it came.
    voice_loss: f64,
    voice_p95: Duration,
    link: LinkStats,
}

fn downlink(net: &Net, i: usize) -> Value {
    let stats = serde_json::to_value(net.core.stats(net.now)).unwrap();
    let id = &net.client(i).session_id;
    stats["rooms"][0]["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["sessionId"] == *id)
        .unwrap()["downlink"]
        .clone()
}

fn kbps(downlink: &Value, field: &str) -> u64 {
    downlink[field].as_u64().unwrap() / 1000
}

/// A hears B's voice alone for a minute, B speaking and falling quiet in
/// turn, and then B shares a screen that A watches.
fn late_share(link: LinkShape) -> Outcome {
    let mut net = Net::new();
    let a = net.join(1);
    let b = net.join(2);
    net.clients[a].downlink = Some(Link::new(link));
    let mic_a = net.publish(a, MediaKind::Audio, "a");
    let mic_b = net.publish(b, MediaKind::Audio, "b");
    net.run_until(Duration::from_secs(10), |n| {
        n.clients.iter().all(|c| c.is_connected())
            && n.clients.iter().all(|c| c.directory.len() == 1)
    });
    let mut feeds = vec![
        Feed::voice(a, mic_a, 9, 80),
        Feed::voice(b, mic_b, VOICE, STUDIO_VOICE).in_spurts(3 * SECOND, 2 * SECOND, 12),
    ];
    play(&mut net, &mut feeds, 60 * SECOND);
    let before = downlink(&net, a);

    let screen = net.publish(b, MediaKind::Video, "screen");
    net.run_until(Duration::from_secs(10), |n| {
        n.client(a).directory.len() == 2
    });
    feeds.push(Feed::camera(b, screen, SHARE, SHARE_BPS, 30));
    let shared_at = net.now;
    let link_before = net.client(a).downlink.as_ref().unwrap().stats;
    let mut samples = Vec::new();
    for _ in 0..WATCH / 5 {
        play(&mut net, &mut feeds, 5 * SECOND);
        let d = downlink(&net, a);
        samples.push(Sample {
            estimate_kbps: kbps(&d, "estimateBps"),
            padding_kbps: kbps(&d, "paddingBps"),
            held: d["heldBack"].as_array().unwrap().len(),
            share_packets: net
                .client(a)
                .received
                .iter()
                .filter(|r| read_payload(&r.packet.payload).is_some_and(|(tag, _)| tag == SHARE))
                .count(),
            queue_drops: net.client(a).downlink.as_ref().unwrap().stats.queue_drops
                - link_before.queue_drops,
        });
    }

    let (voice_loss, voice_p95) = voice_since(&net, a, &feeds[1], shared_at);
    let link = net.client(a).downlink.as_ref().unwrap().stats;
    Outcome {
        measured_before: before["measured"] == true,
        estimate_before_kbps: kbps(&before, "estimateBps"),
        samples,
        voice_loss,
        voice_p95,
        link: LinkStats {
            offered: link.offered - link_before.offered,
            delivered: link.delivered - link_before.delivered,
            delivered_bytes: link.delivered_bytes - link_before.delivered_bytes,
            queue_drops: link.queue_drops - link_before.queue_drops,
            burst_drops: link.burst_drops - link_before.burst_drops,
            max_queueing: link.max_queueing,
        },
    }
}

/// The share of `voice` sent since `since` that never reached receiver `i`,
/// and how late the slowest twentieth of what did came.
fn voice_since(net: &Net, i: usize, voice: &Feed, since: Instant) -> (f64, Duration) {
    // Packets of the last half second may still be on their way.
    let counted = |n: u32| {
        voice
            .sent_at(n)
            .is_some_and(|at| at >= since && at + Duration::from_millis(500) <= net.now)
    };
    let sent = (0..voice.sent).filter(|n| counted(*n)).count();
    let mut seen = BTreeSet::new();
    let mut delays = Vec::new();
    for r in &net.client(i).received {
        if let Some((tag, n)) = read_payload(&r.packet.payload)
            && tag == voice.tag
            && counted(n)
            && seen.insert(n)
            && let Some(at) = voice.sent_at(n)
        {
            delays.push(r.at - at);
        }
    }
    delays.sort();
    let p95 = delays
        .get(((delays.len() as f64 - 1.0) * 0.95).round() as usize)
        .copied()
        .unwrap_or_default();
    (1.0 - seen.len() as f64 / sent.max(1) as f64, p95)
}

impl Outcome {
    fn link_loss(&self) -> f64 {
        self.link.burst_drops as f64 / self.link.offered.max(1) as f64
    }

    fn describe(&self) -> String {
        let samples: Vec<String> = self
            .samples
            .iter()
            .map(|s| {
                format!(
                    "{} kbit/s, padding {}, held {}, {} packets, {} dropped",
                    s.estimate_kbps, s.padding_kbps, s.held, s.share_packets, s.queue_drops
                )
            })
            .collect();
        format!(
            "estimate before {} kbit/s; every 5 s: [{}]; voice lost {:.1}% p95 {} ms; \
             queue drops {}",
            self.estimate_before_kbps,
            samples.join("; "),
            self.voice_loss * 100.0,
            self.voice_p95.as_millis(),
            self.link.queue_drops,
        )
    }
}

#[test]
fn a_share_that_starts_after_only_voices_reaches_a_receiver_with_room() {
    for link_kbps in [20_000, 5_000] {
        let call = late_share(wan(link_kbps));
        let seen = call.describe();
        eprintln!("{link_kbps} kbit/s of room: {seen}");

        // A minute of voices left the estimate far below what the share
        // needs, though the link has the room.
        assert!(call.measured_before, "{link_kbps}: {seen}");
        assert!(
            call.estimate_before_kbps * 1000 < SHARE_BPS / 2,
            "{link_kbps}: {seen}"
        );

        // Within half a minute the picture is no longer held back, and it
        // stays so. It comes after one padding trial on the slower of these
        // links and after a second one on the faster.
        assert!(
            call.samples[5..].iter().all(|s| s.held == 0),
            "{link_kbps}: {seen}"
        );
        // From then on every packet of it comes: about 285 a second.
        let (from, to) = (&call.samples[5], call.samples.last().unwrap());
        let seconds = (call.samples.len() - 6) as f64 * 5.0;
        let rate = (to.share_packets - from.share_packets) as f64 / seconds;
        assert!(
            rate > 270.0,
            "{link_kbps}: {rate:.0} packets a second, {seen}"
        );

        // Finding the room costs the voice nothing beyond the link's own
        // losses.
        assert_eq!(call.link.queue_drops, 0, "{link_kbps}: {seen}");
        assert!(
            call.voice_loss <= call.link_loss() * 1.5 + 0.005,
            "{link_kbps}: {seen}"
        );
        assert!(
            call.voice_p95 < Duration::from_millis(150),
            "{link_kbps}: {seen}"
        );
    }
}

#[test]
fn a_share_that_starts_after_only_voices_stays_held_on_a_link_too_slow_for_it() {
    // The voice at its highest quality takes most of this link already.
    let call = late_share(wan(400));
    let seen = call.describe();
    eprintln!("400 kbit/s: {seen}");

    // The picture is held back from the first look on, and nothing more of
    // it is sent.
    assert!(call.samples.iter().all(|s| s.held == 1), "{seen}");
    let (first, last) = (&call.samples[0], call.samples.last().unwrap());
    assert_eq!(first.share_packets, last.share_packets, "{seen}");
    // It is far out of reach, so no padding fills the link in front of the
    // voice. What was sent of the picture before it was held back is all
    // that ever overfills the link: nothing is dropped for want of room
    // after the first five seconds, and the voice loses little over the
    // minute.
    assert!(call.samples.iter().all(|s| s.padding_kbps == 0), "{seen}");
    assert!(
        call.samples
            .iter()
            .all(|s| s.queue_drops == first.queue_drops),
        "{seen}"
    );
    assert!(call.voice_loss < 0.05, "{seen}");
    assert!(call.voice_p95 < Duration::from_millis(150), "{seen}");
}

#[test]
fn a_share_of_one_encoding_never_reaches_a_receiver_whose_link_is_below_it() {
    // The path measured to one remote member: about 1.5 Mbit/s. The default
    // share asks up to 2.5 Mbit/s in its single encoding.
    let call = late_share(wan(1_500));
    let seen = call.describe();
    eprintln!("1.5 Mbit/s: {seen}");

    // It is held back from the first look to the last, out of reach of any
    // padding trial, and nothing of it arrives after the first seconds: the
    // media server can only send the one encoding or none.
    assert!(call.samples.iter().all(|s| s.held == 1), "{seen}");
    assert!(call.samples.iter().all(|s| s.padding_kbps == 0), "{seen}");
    let (first, last) = (&call.samples[0], call.samples.last().unwrap());
    assert_eq!(first.share_packets, last.share_packets, "{seen}");
    // The link has room for a picture most of the time: a lower encoding of
    // the same share would fit where this one cannot.
    let roomy = call
        .samples
        .iter()
        .filter(|s| s.estimate_kbps >= 800)
        .count();
    assert!(roomy * 4 >= call.samples.len() * 3, "{seen}");
}
