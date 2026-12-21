use super::*;
use crate::voice::{devices::Routes, fx};

/// `n` stereo frames, both channels `level`.
fn stereo(n: usize, level: f32) -> Vec<f32> {
    vec![level; n * 2]
}

/// Everything waiting in a tap, oldest first.
fn waiting(tap: &Tap) -> Vec<f32> {
    tap.queue().lock().unwrap().iter().copied().collect()
}

/// One side of what waits in a stereo tap or speaker: 0 left, 1 right.
fn side(samples: &[f32], which: usize) -> Vec<f32> {
    samples.iter().skip(which).step_by(2).copied().collect()
}

#[test]
fn a_page_tap_keeps_left_and_right_at_48_khz_and_a_message_tap_is_mono() {
    let tap = Tap::detached(Kind::Game);
    // Stereo at 48 kHz stays as it is, sample for sample.
    let pair: Vec<f32> = (0..480).flat_map(|_| [0.2, 0.6]).collect();
    tap.push(48_000, 2, &pair);
    assert_eq!(tap.queued(), Duration::from_millis(10));
    assert_eq!(waiting(&tap), pair);
    tap.queue().lock().unwrap().clear();
    // Mono, and more channels than two, play in the middle.
    tap.push(48_000, 1, &[0.3; 4]);
    tap.push(48_000, 6, &[1., 0.5, 0., 0., 0., 0.]);
    let middle: Vec<f32> = [0.3; 8].into_iter().chain([0.25, 0.25]).collect();
    assert_eq!(waiting(&tap), middle);
    tap.queue().lock().unwrap().clear();
    // A message's tap takes the mean.
    let message = Tap::detached(Kind::Media);
    message.push(48_000, 2, &pair);
    assert_eq!(message.queued(), Duration::from_millis(10));
    assert!(waiting(&message).iter().all(|x| (x - 0.4).abs() < 1e-6));
    // A 1 kHz tone at 44.1 kHz comes out at 48 kHz, at its level, on each
    // side through a converter of its own.
    let tone: Vec<f32> = (0..4410)
        .map(|i| (std::f32::consts::TAU * 1000. * i as f32 / 44_100.).sin() * 0.5)
        .flat_map(|x| [x, -x])
        .collect();
    tap.push(44_100, 2, &tone[..4410]);
    tap.push(44_100, 2, &tone[4410..]);
    let out = waiting(&tap);
    let (left, right) = (side(&out, 0), side(&out, 1));
    // 100 ms, less what the filter still holds.
    assert!(
        (4_750..=4_800).contains(&left.len()),
        "{} frames",
        left.len()
    );
    assert_eq!(out.len(), left.len() * 2);
    let peak = left[2_400..].iter().fold(0f32, |m, x| m.max(x.abs()));
    assert!((peak - 0.5).abs() < 0.01, "peak {peak}");
    assert!(left.iter().zip(&right).all(|(l, r)| (l + r).abs() < 1e-6));
    // Nothing a device could be is taken, and a broken sample is silence.
    let before = out.len();
    tap.push(48_000, 0, &[0.5; 8]);
    tap.push(4_000, 1, &[0.5; 8]);
    tap.push(1_000_000, 1, &[0.5; 8]);
    assert_eq!(tap.queue().lock().unwrap().len(), before);
    tap.push(48_000, 2, &[f32::NAN, 2.]);
    assert_eq!(waiting(&tap)[before..], [0., 1.]);
}

#[test]
fn a_tap_keeps_the_newest_200_ms() {
    let tap = Tap::detached(Kind::Game);
    for packet in 0..30 {
        let samples: Vec<f32> = (0..480).map(|i| (packet * 480 + i) as f32 * 1e-5).collect();
        tap.push(48_000, 1, &samples);
    }
    assert_eq!(tap.queued(), Duration::from_millis(200));
    let kept = waiting(&tap);
    assert_eq!(kept.len(), MOST * 2);
    // The oldest 100 ms went, whole frames at a time.
    assert_eq!(side(&kept, 0), side(&kept, 1));
    assert!((kept[0] - 4_800. * 1e-5).abs() < 1e-7);
    assert!((kept[MOST * 2 - 1] - 14_399. * 1e-5).abs() < 1e-7);
}

#[test]
fn a_game_fills_up_before_it_plays_and_skips_ahead_when_late() {
    let tap = Tap::detached(Kind::Game);
    let mut frame = [0.; N];
    // 10 ms is not enough to start on.
    tap.push(48_000, 2, &stereo(480, 0.5));
    assert!(!tap.mix(&mut frame));
    assert_eq!(tap.queued(), Duration::from_millis(10));
    // At 40 ms it plays, 20 ms at a time, at its level.
    tap.push(48_000, 2, &stereo(1_440, 0.5));
    assert!(tap.mix(&mut frame));
    assert!(frame.iter().all(|x| (x - 0.5).abs() < 1e-6));
    assert_eq!(tap.queued(), Duration::from_millis(20));
    assert!(tap.mix(&mut [0.; N]));
    // Run dry, it waits for 40 ms again rather than play every scrap.
    assert!(!tap.mix(&mut [0.; N]));
    tap.push(48_000, 2, &stereo(480, 0.5));
    assert!(!tap.mix(&mut [0.; N]));
    // Far behind, it skips to 40 ms behind before it plays.
    tap.push(48_000, 2, &stereo(4_800, 0.5));
    assert!(tap.mix(&mut [0.; N]));
    assert_eq!(tap.queued(), Duration::from_millis(20));
    // A finished game plays what it has at once.
    let tap = Tap::detached(Kind::Game);
    tap.push(48_000, 2, &stereo(480, 0.5));
    let end = tap.clone();
    tap.finish();
    assert!(end.ended());
    let mut frame = [0.; N];
    assert!(end.mix(&mut frame));
    assert!(frame[..480].iter().all(|x| (x - 0.5).abs() < 1e-6));
    assert!(frame[480..].iter().all(|x| *x == 0.));
}

#[test]
fn a_new_gain_ramps_over_one_frame_and_a_muted_tap_is_not_heard() {
    let taps = Taps::testing();
    let tap = taps.open(Kind::Media);
    tap.queue().lock().unwrap().extend([1.; N * 3]);
    assert!(taps.sounding());
    tap.set_gain(0.);
    let mut frame = [0.; N];
    assert!(taps.mix(&mut frame), "the ramp down is heard");
    assert!((frame[0] - (1. - 1. / N as f32)).abs() < 1e-6);
    assert!(frame.windows(2).all(|w| w[1] <= w[0]));
    assert_eq!(frame[N - 1], 0.);
    // Muted, it still moves on, unheard, and keeps no speaker open.
    assert!(!taps.sounding());
    let mut frame = [0.; N];
    assert!(!taps.mix(&mut frame));
    assert!(frame.iter().all(|x| *x == 0.));
    assert_eq!(tap.queued(), Duration::from_millis(20));
    tap.set_gain(f32::NAN);
    assert_eq!(tap.gain(), 0.);
    tap.set_gain(1.);
    assert!(taps.sounding());
    // Dropped, it leaves the mixer at once, with what it held.
    drop(tap);
    assert_eq!(taps.count(), 0);
    assert!(!taps.sounding());
}

#[test]
fn the_call_plays_taps_after_its_output_level_and_while_deafened() {
    let taps = Taps::testing();
    let mut mixer = crate::voice::audio::Mixer::new().unwrap();
    let mut routes = Routes::default();
    routes.tuning.output_volume = 0;
    mixer.configure(&routes).unwrap();
    let mut sounds = fx::Player::on(taps);
    sounds.take_taps();
    assert!(!sounds.active());
    let tap = taps.open(Kind::Media);
    tap.queue().lock().unwrap().extend([0.5; N]);
    // What the gates for a deafened seat ask: the speaker stays and the
    // call's frame is made.
    assert!(sounds.active());
    let now = Instant::now();
    let played = mixer.frame(
        &mut Default::default(),
        Some(&mut sounds),
        now,
        now,
        &mut |_| {},
    );
    assert!(
        played.iter().all(|x| (x - 0.5).abs() < 1e-6),
        "a call at zero volume still plays it"
    );
    assert!(!sounds.active(), "once played, nothing keeps the speaker");
}

#[test]
fn a_game_short_of_starting_keeps_no_speaker() {
    let taps = Taps::testing();
    let tap = taps.open(Kind::Game);
    tap.push(48_000, 1, &[0.5; 480]);
    assert!(!taps.sounding(), "10 ms of a stalled game");
    tap.push(48_000, 1, &[0.5; PRIME - 480]);
    assert!(taps.sounding(), "enough to start on");
    drop(tap);
    let end = taps.open(Kind::Game);
    end.push(48_000, 1, &[0.5; 480]);
    assert!(!taps.sounding());
    end.finish();
    assert!(taps.sounding(), "a finished game plays what it has");
}

#[test]
fn the_speaker_thread_starts_with_a_tap_and_ends_after_the_last() {
    let taps = Taps::testing();
    let speaking = || taps.list.lock().unwrap().speaking;
    for _ in 0..2 {
        let tap = taps.open(Kind::Media);
        taps.wake();
        assert!(speaking());
        // A second wake starts no second thread.
        taps.wake();
        tap.queue().lock().unwrap().extend([0.5; N]);
        let started = Instant::now();
        while !tap.queue().lock().unwrap().is_empty() {
            assert!(
                started.elapsed() < Duration::from_secs(5),
                "it plays the tap"
            );
            std::thread::sleep(LOOK);
        }
        drop(tap);
        let started = Instant::now();
        while speaking() {
            assert!(started.elapsed() < LINGER * 5, "it never ended");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

#[test]
fn a_finished_tap_plays_out_then_leaves() {
    let taps = Taps::testing();
    let tap = taps.open(Kind::Game);
    tap.push(48_000, 1, &[0.25; N + 480]);
    tap.finish();
    assert_eq!(taps.count(), 1, "it stays for what it holds");
    let mut frame = [0.; N];
    assert!(taps.mix(&mut frame));
    assert!(frame.iter().all(|x| (x - 0.25).abs() < 1e-6));
    let mut frame = [0.; N];
    assert!(taps.mix(&mut frame));
    assert!(frame[..480].iter().all(|x| (x - 0.25).abs() < 1e-6));
    assert_eq!(taps.count(), 0);
}

/// 10 ms of a 440 Hz tone at `rate` on the left only, from frame `at`.
fn left_only(rate: u32, at: usize) -> Vec<f32> {
    let per = rate as usize / 100;
    (at..at + per)
        .map(|i| (std::f32::consts::TAU * 440. * i as f32 / rate as f32).sin() * 0.5)
        .flat_map(|x| [x, 0.])
        .collect()
}

#[test]
fn a_page_heard_on_the_left_stays_on_the_left_outside_a_call() {
    for rate in [48_000, 44_100] {
        let per = rate as usize / 100;
        let taps = Taps::testing();
        let tap = taps.open(Kind::Game);
        let mut speaker = taps.speaker();
        let played = speaker.playback();
        played.lock().unwrap().clear();
        // 200 ms, 10 ms at a time, as the helper sends it.
        let mut heard = Vec::new();
        for packet in 0..20 {
            tap.push(rate, 2, &left_only(rate, packet * per));
            speaker.step(Instant::now());
            heard.extend(played.lock().unwrap().drain(..));
        }
        assert!(
            side(&heard, 1).iter().all(|x| *x == 0.),
            "{rate} Hz: the right is silent"
        );
        let peak = side(&heard, 0).iter().fold(0f32, |m, x| m.max(x.abs()));
        assert!(
            (0.48..=0.52).contains(&peak),
            "{rate} Hz: the left plays, peak {peak}"
        );
        // In a call the same sound is in the middle, at half its level.
        let _draining = taps.draining();
        for packet in 20..25 {
            tap.push(rate, 2, &left_only(rate, packet * per));
        }
        let mut frame = [0.; N];
        assert!(taps.mix(&mut frame));
        let peak = frame.iter().fold(0f32, |m, x| m.max(x.abs()));
        assert!((0.24..=0.26).contains(&peak), "{rate} Hz: peak {peak}");
    }
}

#[test]
fn a_source_that_panicked_holding_its_queue_leaves_the_mixer_working() {
    let taps = Taps::testing();
    let tap = taps.open(Kind::Media);
    tap.queue().lock().unwrap().extend([0.5; N]);
    let held = tap.clone();
    let _ = std::thread::spawn(move || {
        let _queue = held.queue().lock().unwrap();
        panic!("a source that fails");
    })
    .join();
    assert!(tap.queue().is_poisoned());
    assert!(taps.sounding());
    let mut frame = [0.; N];
    assert!(taps.mix(&mut frame));
    assert!(frame.iter().all(|x| (x - 0.5).abs() < 1e-6));
    tap.push(48_000, 1, &[0.25; 480]);
    assert_eq!(tap.queued(), Duration::from_millis(10));
}

#[test]
fn a_speaker_thread_that_panicked_lets_the_next_tap_start_another() {
    let taps = Taps::testing();
    let speaking = || taps.list.lock().unwrap().speaking;
    taps.choose(Some("broken"));
    let tap = taps.open(Kind::Media);
    taps.wake();
    let started = Instant::now();
    while speaking() {
        assert!(started.elapsed() < Duration::from_secs(5), "never let go");
        std::thread::sleep(LOOK);
    }
    // Another speaker comes up and plays the tap.
    taps.choose(None);
    tap.queue().lock().unwrap().extend([0.5; N]);
    taps.wake();
    assert!(speaking());
    let started = Instant::now();
    while !tap.queue().lock().unwrap().is_empty() {
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "it plays the tap"
        );
        std::thread::sleep(LOOK);
    }
}

/// Sample `id` of the test's source: each a value of its own.
fn sample(id: u32) -> f32 {
    id as f32 * 1e-5
}
fn id(x: f32) -> u32 {
    (x * 1e5).round() as u32
}

#[test]
fn the_speaker_hands_a_game_to_the_call_and_back_without_loss_or_doubling() {
    let taps = Taps::testing();
    let tap = taps.open(Kind::Game);
    let mut speaker = taps.speaker();
    let played = speaker.playback();
    let mut sent = 0u32;
    // Every sample that reached a speaker, the shared one's or the call's.
    let mut heard = Vec::new();
    let mut draining = None;
    for look in 0..100 {
        // The helper sends 10 ms a look, and the device takes 10 ms.
        let packet: Vec<f32> = (0..480)
            .flat_map(|_| {
                sent += 1;
                [sample(sent); 2]
            })
            .collect();
        tap.push(48_000, 2, &packet);
        // A call is up for 300 ms in the middle.
        match look {
            30 => draining = Some(taps.draining()),
            60 => draining = None,
            _ => {}
        }
        assert!(speaker.step(Instant::now()));
        if draining.is_some() && look % 2 == 0 {
            let mut frame = [0.; N];
            taps.mix(&mut frame);
            heard.extend(frame);
        }
        {
            // Left and right are the same here: one side is every sample.
            let mut q = played.lock().unwrap();
            let n = q.len().min(960);
            heard.extend(q.drain(..n).step_by(2));
        }
        if look == 50 {
            assert!(speaker.side.stream.is_none(), "it stood aside");
        }
    }
    assert!(speaker.side.stream.is_some(), "and came back");
    // The game stops: what is left plays out on the speaker.
    tap.finish();
    for _ in 0..50 {
        speaker.step(Instant::now());
        heard.extend(played.lock().unwrap().drain(..).step_by(2));
    }
    assert_eq!(taps.count(), 0);
    let mut ids: Vec<u32> = heard.into_iter().filter(|x| *x != 0.).map(id).collect();
    ids.sort_unstable();
    assert_eq!(ids.len(), sent as usize, "nothing lost or doubled");
    assert!(ids.iter().enumerate().all(|(i, id)| *id == i as u32 + 1));
}

#[test]
fn the_speaker_follows_the_chosen_output_and_closes_after_the_last_tap() {
    OPENED.with(|opened| opened.borrow_mut().clear());
    let taps = Taps::testing();
    taps.choose(Some("USB"));
    let tap = taps.open(Kind::Media);
    let mut speaker = taps.speaker();
    let now = Instant::now();
    assert!(speaker.step(now));
    // A choice that is not there gives way to the system's speaker.
    taps.choose(Some("gone"));
    assert!(speaker.step(now));
    assert!(speaker.side.stream.is_some());
    let tried = OPENED.with(|opened| opened.borrow().clone());
    assert_eq!(tried, [Some("USB".into()), Some("gone".into()), None]);
    drop(tap);
    assert!(speaker.step(now));
    assert!(speaker.step(now + LINGER / 2));
    assert!(!speaker.step(now + LINGER));
}

/// From a packet's arrival to its first sample reaching the device, over a
/// simulated 20 s of a game sending 10 ms packets up to `jitter` ms late,
/// with a device that takes 10 ms every 10 ms. Prints p50, p95 and the
/// worst in ms, and counts the 10 ms the device played with a gap in the
/// game once it had started.
fn simulate(jitter: u64, call: bool) -> (Vec<u64>, usize) {
    let taps = Taps::testing();
    let tap = taps.open(Kind::Game);
    let mut speaker = taps.speaker();
    let _draining = call.then(|| taps.draining());
    let playback = if call { queue() } else { speaker.playback() };
    // The call's speaker is mono; the shared one holds left and right.
    let sides = if call { 1 } else { 2 };
    let t0 = Instant::now();
    let mut seed = 7u64;
    let mut sent = 0u32;
    let mut due = Vec::new();
    let mut arrived = std::collections::HashMap::new();
    let mut latency = Vec::new();
    let mut short = 0;
    for packet in 0..2_000u64 {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        let late = if jitter == 0 {
            0
        } else {
            (seed >> 33) % (jitter + 1)
        };
        due.push(packet * 10 + late);
    }
    // Late packets keep their order, as a stream does.
    for i in 1..due.len() {
        due[i] = due[i].max(due[i - 1]);
    }
    let mut next = 0;
    for ms in 0..20_000u64 {
        let now = t0 + Duration::from_millis(ms);
        while next < due.len() && due[next] <= ms {
            let first = sent + 1;
            let packet: Vec<f32> = (0..480)
                .map(|_| {
                    sent += 1;
                    sample(sent)
                })
                .collect();
            arrived.insert(first, ms);
            tap.push(48_000, 1, &packet);
            next += 1;
        }
        // The call's loop keeps its speaker at the same level, every 10 ms.
        if call && ms % 10 == 0 {
            let mut q = playback.lock().unwrap();
            while q.len() < FAKE_LEVEL {
                let mut frame = [0.; N];
                taps.mix(&mut frame);
                q.extend(frame);
            }
        }
        if !call && ms % 5 == 0 {
            speaker.step(now);
        }
        if ms % 10 == 0 {
            let mut q = playback.lock().unwrap();
            let n = q.len().min(480 * sides);
            let mut gap = n < 480 * sides;
            for x in q.drain(..n).step_by(sides) {
                gap |= x == 0.;
                if let Some(at) = arrived.remove(&id(x)) {
                    latency.push(ms - at);
                }
            }
            // Once the game has started, and before it ends.
            short += usize::from(gap && !latency.is_empty() && ms < 19_900);
        }
    }
    latency.sort_unstable();
    (latency, short)
}

#[test]
#[ignore = "measures how long a game's sound waits; run by hand"]
fn measure_game_latency() {
    for call in [false, true] {
        for jitter in [0, 4, 8, 15] {
            let (l, short) = simulate(jitter, call);
            println!(
                "{} jitter {jitter:>2} ms: p50 {} p95 {} worst {} ms, gaps {short}",
                if call { "call   " } else { "speaker" },
                l[l.len() / 2],
                l[l.len() * 95 / 100],
                l[l.len() - 1],
            );
        }
    }
}
