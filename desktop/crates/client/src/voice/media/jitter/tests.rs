use super::*;
use std::{f32::consts::PI, time::Duration};

const SEQ: u64 = 1_000;
const TIME: u64 = 5_000_000;

/// Something like a voice: three harmonics on a pitch that glides between
/// 100 and 180 Hz, in syllables of 300 ms with 150 ms pauses between them.
fn speech(n: usize) -> f32 {
    let t = n as f32 / 48_000.;
    let syllable = t % 0.45;
    if syllable > 0.3 {
        return 0.;
    }
    let envelope = (syllable / 0.3 * PI).sin();
    let phase = 2. * PI * (140. * t - 40. / (2. * PI * 3.) * (2. * PI * 3. * t).cos());
    0.3 * envelope * (phase.sin() + 0.5 * (2. * phase).sin() + 0.25 * (3. * phase).sin())
}

fn encode(frames: usize, fec: bool) -> Vec<Vec<u8>> {
    let mut encoder =
        opus::Encoder::new(48_000, opus::Channels::Mono, opus::Application::Voip).unwrap();
    encoder.set_bitrate(opus::Bitrate::Bits(24_000)).unwrap();
    if fec {
        encoder.set_inband_fec(true).unwrap();
        encoder.set_packet_loss_perc(20).unwrap();
    }
    (0..frames)
        .map(|f| {
            let pcm: Vec<f32> = (f * FRAME..(f + 1) * FRAME).map(speech).collect();
            encoder.encode_vec_float(&pcm, 1275).unwrap()
        })
        .collect()
}

struct Sent {
    seq: u64,
    time: u64,
    at: f64,
    payload: Vec<u8>,
}

/// One packet a frame, sent every 20 ms, arriving at `at(i)` ms or lost.
fn stream(packets: &[Vec<u8>], at: impl Fn(usize) -> Option<f64>) -> Vec<Sent> {
    packets
        .iter()
        .enumerate()
        .filter_map(|(i, payload)| {
            Some(Sent {
                seq: SEQ + i as u64,
                time: TIME + (i * FRAME) as u64,
                at: at(i)?,
                payload: payload.clone(),
            })
        })
        .collect()
}

fn even(i: usize) -> f64 {
    30. + 20. * i as f64
}

fn every_20ms(from: f64, until: f64) -> impl Iterator<Item = f64> {
    (0..)
        .map(move |j| from + 20. * f64::from(j))
        .take_while(move |t| *t < until)
}

#[derive(Default)]
struct Run {
    out: Vec<f32>,
    sounding: Vec<bool>,
    /// At each pull: when, the delay held just before it, the target, and
    /// the counts so far.
    trace: Vec<(f64, f32, f32, Stats)>,
    stats: Stats,
}

/// Plays what was sent, pulling a frame at each of `pulls` ms on a clock
/// that starts at zero. Packets are read just before the pull that follows
/// their arrival, as the call's loop reads them.
fn play<C: Codec>(
    jitter: &mut Jitter<C>,
    mut sent: Vec<Sent>,
    pulls: impl IntoIterator<Item = f64>,
) -> Run {
    sent.sort_by(|a, b| a.at.total_cmp(&b.at));
    let start = Instant::now();
    let at = |ms: f64| start + Duration::from_secs_f64(ms / 1000.);
    let mut sent = sent.into_iter().peekable();
    let mut run = Run::default();
    for ms in pulls {
        while let Some(p) = sent.next_if(|p| p.at <= ms) {
            jitter.push(p.seq, p.time, at(p.at), p.payload);
        }
        run.trace
            .push((ms, jitter.delay_ms(), jitter.target_ms(), jitter.stats));
        let mut frame = [0.; FRAME];
        run.sounding.push(jitter.pull(at(ms), &mut frame));
        run.out.extend(frame);
    }
    run.stats = jitter.stats;
    run
}

fn opus() -> Jitter {
    Jitter::opus().unwrap()
}

/// The counts at the first pull from `ms` on.
fn stats_at(run: &Run, ms: f64) -> Stats {
    run.trace.iter().find(|t| t.0 >= ms).unwrap().3
}

#[test]
fn an_even_stream_plays_at_the_target_without_repairs() {
    let packets = encode(250, false);
    let run = play(
        &mut opus(),
        stream(&packets, |i| Some(even(i))),
        every_20ms(5., 5_200.),
    );
    let s = run.stats;
    assert_eq!(s.played, 250);
    assert_eq!(
        (
            s.recovered,
            s.concealed,
            s.late,
            s.dropped,
            s.shortened,
            s.lengthened
        ),
        (0, 0, 0, 0, 0, 0)
    );
    for &(ms, delay, target, _) in run.trace.iter().filter(|t| (200.0..5_000.).contains(&t.0)) {
        assert!(
            target == MIN_TARGET && (delay - target).abs() <= 20.,
            "{ms}: {delay}"
        );
    }
}

#[test]
fn the_target_follows_jitter_and_comes_back_down() {
    let packets = encode(1_500, false);
    let mut seed = 7u32;
    let late: Vec<f64> = (0..packets.len())
        .map(|i| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            if i < 500 {
                f64::from(seed >> 8) / f64::from(1u32 << 24) * 80.
            } else {
                0.
            }
        })
        .collect();
    let run = play(
        &mut opus(),
        stream(&packets, |i| Some(even(i) + late[i])),
        every_20ms(5., 30_100.),
    );
    // Up to 80 ms late: the target covers 95% of that, plus its margin.
    for &(ms, _, target, _) in run
        .trace
        .iter()
        .filter(|t| (5_000.0..10_000.).contains(&t.0))
    {
        assert!((85.0..=110.).contains(&target), "{ms}: target {target}");
    }
    let (before, after) = (stats_at(&run, 5_000.), stats_at(&run, 10_000.));
    let repaired = after.concealed + after.dry - before.concealed - before.dry;
    let played = after.played - before.played;
    assert!(repaired * 100 <= played * 2, "{repaired} of {played}");
    // Ten seconds after the link evened out, the target is back at its
    // floor and the delay has followed it down.
    let &(_, delay, target, _) = run.trace.iter().rev().find(|t| t.0 < 29_900.).unwrap();
    assert!(
        target == MIN_TARGET && delay <= target + 20.,
        "{delay} {target}"
    );
    assert!(run.stats.shortened > 0 && run.stats.dropped == 0);
}

struct NoFec(opus::Decoder);
impl Codec for NoFec {
    fn decode(&mut self, packet: &[u8], out: &mut [f32]) -> Option<usize> {
        Codec::decode(&mut self.0, packet, out)
    }
    fn recover(&mut self, _: &[u8], _: &mut [f32]) -> Option<usize> {
        None
    }
    fn conceal(&mut self, out: &mut [f32]) -> Option<usize> {
        Codec::conceal(&mut self.0, out)
    }
}

#[test]
fn a_lost_packet_comes_back_from_fec_closer_than_concealed() {
    let packets = encode(300, true);
    let lost = |i: &usize| *i >= 20 && i % 7 == 3;
    let kept = |i: usize| (!lost(&i)).then(|| even(i));
    let reference = play(
        &mut opus(),
        stream(&packets, |i| Some(even(i))),
        every_20ms(5., 6_200.),
    );
    let fec = play(&mut opus(), stream(&packets, kept), every_20ms(5., 6_200.));
    let decoder = opus::Decoder::new(48_000, opus::Channels::Mono).unwrap();
    let plc = play(
        &mut Jitter::new(NoFec(decoder)),
        stream(&packets, kept),
        every_20ms(5., 6_200.),
    );
    let losses = (0..packets.len()).filter(lost).count() as u64;
    assert_eq!((fec.stats.recovered, fec.stats.concealed), (losses, 0));
    assert_eq!((plc.stats.recovered, plc.stats.concealed), (0, losses));
    // Nothing is stretched, so packet `i` plays at pull `start + i` in all three.
    let start = reference.sounding.iter().position(|s| *s).unwrap();
    for run in [&fec, &plc] {
        assert_eq!(run.sounding.iter().position(|s| *s), Some(start));
        assert_eq!((run.stats.shortened, run.stats.lengthened), (0, 0));
    }
    let snr = |run: &Run| {
        let (mut signal, mut noise) = (0f64, 0f64);
        for i in (0..packets.len()).filter(lost) {
            let frame = (start + i) * FRAME..(start + i + 1) * FRAME;
            for (a, b) in reference.out[frame.clone()].iter().zip(&run.out[frame]) {
                signal += f64::from(*a).powi(2);
                noise += f64::from(a - b).powi(2);
            }
        }
        10. * (signal / noise).log10()
    };
    let (with, without) = (snr(&fec), snr(&plc));
    assert!(
        with > without + 3. && with > 3.,
        "FEC {with:.1} dB, concealed {without:.1} dB"
    );
}

#[test]
fn a_stall_drains_back_to_the_target_within_a_second() {
    let packets = encode(400, false);
    // The network holds 300 ms of packets back and hands them over at once.
    let network = |i: usize| {
        Some(if (100..115).contains(&i) {
            even(115)
        } else {
            even(i)
        })
    };
    // The receiver itself stops for 300 ms: what came meanwhile is read at
    // its end, and one pull stands in for the fifteen it missed.
    let local = |i: usize| {
        Some(if (2_000.0..2_300.).contains(&even(i)) {
            2_300.
        } else {
            even(i)
        })
    };
    let mut stalled: Vec<f64> = every_20ms(5., 8_100.)
        .filter(|t| !(2_000.0..2_300.).contains(t))
        .chain([2_300.])
        .collect();
    stalled.sort_by(f64::total_cmp);
    for (name, run) in [
        (
            "network",
            play(
                &mut opus(),
                stream(&packets, network),
                every_20ms(5., 8_100.),
            ),
        ),
        ("local", play(&mut opus(), stream(&packets, local), stalled)),
    ] {
        // The pull that reads the burst still sees it all, and drops it.
        let end = 2_330.;
        for &(ms, delay, target, _) in run.trace.iter().filter(|t| t.0 > end + 20. && t.0 < 7_900.)
        {
            assert!(delay <= target + CAP, "{name} {ms}: {delay}");
            if ms > end + 1_000. {
                assert!(delay <= target + 40., "{name} {ms}: {delay} over {target}");
            }
        }
        assert!(run.stats.dropped > 0, "{name}");
        // The voice plays on without a gap once the stall is over.
        let after = run.trace.iter().position(|t| t.0 > end + 100.).unwrap();
        let until = run.trace.iter().position(|t| t.0 > 7_900.).unwrap();
        assert!(run.sounding[after..until].iter().all(|s| *s), "{name}");
    }
}

#[test]
fn a_drifting_clock_is_absorbed_by_shortening_and_lengthening() {
    let packets = encode(3_000, false);
    for spacing in [19.9, 20.1] {
        let run = play(
            &mut opus(),
            stream(&packets, |i| Some(30. + spacing * i as f64)),
            every_20ms(5., 60_400.),
        );
        for &(ms, delay, target, _) in run
            .trace
            .iter()
            .filter(|t| (5_000.0..59_000.).contains(&t.0))
        {
            assert!((delay - target).abs() <= 40., "{spacing} {ms}: {delay}");
        }
        let (from, to) = (stats_at(&run, 5_000.), stats_at(&run, 59_000.));
        assert_eq!(
            (to.dry - from.dry, to.concealed - from.concealed, to.dropped),
            (0, 0, 0),
            "{spacing}"
        );
        if spacing < 20. {
            assert!(to.shortened > from.shortened, "{spacing}");
        } else {
            assert!(to.lengthened > from.lengthened, "{spacing}");
        }
    }
}

#[test]
fn a_new_talk_spurt_is_no_loss_and_starts_at_the_target() {
    let packets = encode(100, false);
    // The sender's gate shut for a second after 50 packets: its media time
    // ran on, its sequence numbers did not.
    let sent = packets
        .iter()
        .enumerate()
        .map(|(i, payload)| {
            let frame = if i < 50 { i } else { i + 50 };
            Sent {
                seq: SEQ + i as u64,
                time: TIME + (frame * FRAME) as u64,
                at: even(frame),
                payload: payload.clone(),
            }
        })
        .collect();
    let run = play(&mut opus(), sent, every_20ms(5., 3_200.));
    let s = run.stats;
    assert_eq!(
        (s.played, s.recovered, s.concealed, s.late, s.dropped),
        (100, 0, 0, 0, 0)
    );
    // The end of the first spurt is concealed briefly, then it is quiet.
    assert_eq!(stats_at(&run, 1_900.).dry, u64::from(DRY_RUN));
    let quiet = run.trace.iter().position(|t| t.0 > 1_200.).unwrap();
    let back = run.trace.iter().position(|t| t.0 > 2_000.).unwrap();
    assert!(run.sounding[quiet..back].iter().all(|s| !s));
    for &(ms, delay, target, _) in run
        .trace
        .iter()
        .filter(|t| (2_150.0..2_950.).contains(&t.0))
    {
        assert!((delay - target).abs() <= 20., "{ms}: {delay}");
    }
}

#[test]
fn reordered_and_repeated_packets_play_in_order() {
    let packets = encode(200, false);
    // Each odd packet overtakes the even one before it, and some come twice.
    let mut sent = stream(&packets, |i| {
        Some(even(i) + if i % 2 == 0 { 12. } else { -12. })
    });
    sent.extend(stream(&packets[..50], |i| {
        (i % 5 == 0).then(|| even(i) + 30.)
    }));
    let run = play(&mut opus(), sent, every_20ms(5., 4_200.));
    let s = run.stats;
    assert_eq!(
        (s.played, s.recovered, s.concealed, s.dropped),
        (200, 0, 0, 0)
    );
    assert_eq!(s.dry, u64::from(DRY_RUN));
}

#[test]
fn a_mid_taken_over_by_another_sender_starts_afresh() {
    let packets = encode(100, false);
    let mut sent = stream(&packets[..50], |i| Some(even(i)));
    // The next person on this mid: sequence numbers just past the first
    // one's, media time far behind.
    sent.extend(packets[50..].iter().enumerate().map(|(i, payload)| Sent {
        seq: SEQ + 60 + i as u64,
        time: 777 + (i * FRAME) as u64,
        at: 1_100. + 20. * i as f64,
        payload: payload.clone(),
    }));
    let run = play(&mut opus(), sent, every_20ms(5., 2_300.));
    assert_eq!(
        (run.stats.resets, run.stats.played, run.stats.late),
        (1, 100, 0)
    );
    let from = run.trace.iter().position(|t| t.0 > 1_200.).unwrap();
    let to = run.trace.iter().position(|t| t.0 > 2_100.).unwrap();
    assert!(run.sounding[from..to].iter().all(|s| *s));
}

#[test]
fn a_stereo_buffer_keeps_the_sides_apart_through_every_repair() {
    // The left alone sounds.
    let mut encoder =
        opus::Encoder::new(48_000, opus::Channels::Stereo, opus::Application::Audio).unwrap();
    encoder.set_bitrate(opus::Bitrate::Bits(160_000)).unwrap();
    let packets: Vec<_> = (0..300)
        .map(|f| {
            let pcm: Vec<[f32; 2]> = (f * FRAME..(f + 1) * FRAME)
                .map(|n| [speech(n), 0.])
                .collect();
            encoder.encode_vec_float(pcm.as_flattened(), 1275).unwrap()
        })
        .collect();
    // One in nine is lost, and for a while they come as late as makes the
    // buffer stretch and then shorten what it plays.
    let late = |i: usize| if (100..140).contains(&i) { 70. } else { 0. };
    let mut sent = stream(&packets, |i| (i % 9 != 4).then(|| even(i) + late(i)));
    sent.sort_by(|a, b| a.at.total_cmp(&b.at));
    let mut sent = sent.into_iter().peekable();
    let mut jitter = Stereo::stereo().unwrap();
    let start = Instant::now();
    let at = |ms: f64| start + Duration::from_secs_f64(ms / 1000.);
    let mut power = [0f64; 2];
    for ms in every_20ms(5., 6_200.) {
        while let Some(p) = sent.next_if(|p| p.at <= ms) {
            jitter.push(p.seq, p.time, at(p.at), p.payload);
        }
        let mut frame = [[0.; 2]; FRAME];
        jitter.pull(at(ms), &mut frame);
        for (side, power) in power.iter_mut().enumerate() {
            *power += frame
                .iter()
                .map(|s| f64::from(s[side]).powi(2))
                .sum::<f64>();
        }
    }
    let stats = jitter.stats;
    assert!(stats.played > 200 && stats.recovered + stats.concealed > 20);
    assert!(stats.lengthened > 0 && stats.shortened > 0, "{stats:?}");
    assert!(power[0] > 100. && power[1] < power[0] * 1e-3, "{power:?}");
}
