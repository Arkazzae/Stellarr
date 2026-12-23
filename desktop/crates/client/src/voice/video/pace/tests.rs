use super::*;

fn picture(due: Option<Instant>) -> Arc<Picture> {
    let picture = Picture::new(2, 2, vec![0; Picture::size(2, 2)], 1).unwrap();
    Arc::new(match due {
        Some(due) => picture.at(due),
        None => picture,
    })
}

/// Numbers that look random and are the same every time.
struct Dice(u64);
impl Dice {
    /// One from 0 to 1.
    fn roll(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// What a display showed of a stream: the pictures a second that were seen,
/// the share that stood for longer or shorter than they should, and the mean
/// time from being taken to being seen, in milliseconds.
struct Seen {
    rate: f64,
    uneven: f64,
    delay: f64,
}

/// A minute of a stream of `fps` on a display of `hz`, over a link whose
/// packets come up to `shake` milliseconds late, from a sender that sends
/// every 20 ms. Read at a tick of 20 ms and shown as they come, or `timed`.
fn watch(fps: f64, hz: f64, shake: f64, timed: bool) -> Seen {
    let mut dice = Dice(0x5eed);
    let zero = Instant::now();
    let ms = |v: f64| Duration::from_secs_f64(v / 1000.);
    let mut pace = Pace::new();
    let count = (fps * 60.) as usize;
    let mut came = vec![];
    let mut last = 0f64;
    for n in 0..count {
        let taken = 1000. + n as f64 * 1000. / fps + dice.roll();
        let sent = ((taken + 5.) / 20.).ceil() * 20.;
        // One in a hundred comes late for real.
        let late = if dice.roll() < 0.01 { 30. } else { 0. };
        last = (sent + 10. + shake * dice.roll() + late).max(last) + 1. + dice.roll();
        came.push((taken, last));
    }
    let mut reel: Option<Reel> = None;
    let mut names = std::collections::HashMap::new();
    let mut seen: Vec<(usize, f64)> = vec![];
    let step = 1000. / hz;
    let (mut refresh, mut next) = (1000. + dice.roll() * step, 0);
    while next < count {
        while next < count {
            let (taken, came) = came[next];
            let read = if timed {
                came
            } else {
                (came / 20.).ceil() * 20.
            };
            if read > refresh {
                break;
            }
            let due = timed.then(|| pace.due((taken * 1000.) as u64, zero + ms(came)));
            let picture = picture(due);
            names.insert(picture.serial(), next);
            match &mut reel {
                Some(reel) => reel.put(picture),
                None => reel = Some(Reel::new(picture)),
            }
            next += 1;
        }
        if let Some(reel) = &mut reel {
            reel.turn(zero + ms(refresh));
            let shown = names[&reel.shown().serial()];
            if seen.last().is_none_or(|(n, _)| *n != shown) {
                seen.push((shown, refresh));
            }
        }
        refresh += step;
    }
    // The delay is learnt within the first seconds.
    seen.retain(|(n, _)| *n >= 3 * fps as usize);
    let uneven = seen.windows(2).filter(|w| {
        let [(a, from), (b, to)] = w else {
            return false;
        };
        let stood = (to - from) / step;
        let should = (b - a) as f64 * hz / fps;
        (stood - should).abs() > 0.99 || b - a > 1
    });
    let delay: f64 = seen.iter().map(|(n, at)| at - came[*n].0).sum();
    Seen {
        rate: seen.len() as f64 / 57.,
        uneven: uneven.count() as f64 / seen.len() as f64,
        delay: delay / seen.len() as f64,
    }
}

/// Pictures taken 60 times a second are all seen on a display of 60 Hz, and
/// at 30 a second each stands for two refreshes, where those shown as a tick
/// of 20 ms finds them do neither.
#[test]
fn pictures_are_seen_as_evenly_as_they_were_taken() {
    for (fps, hz, shake) in [
        (60., 60., 1.),
        (60., 60., 12.),
        (60., 59.94, 6.),
        (60., 144., 6.),
        (30., 60., 1.),
        (30., 60., 12.),
        (24., 60., 6.),
        (30., 144., 6.),
    ] {
        let [before, after] = [false, true].map(|timed| watch(fps, hz, shake, timed));
        for (how, seen) in [("read at a tick", &before), ("timed", &after)] {
            println!(
                "{fps} a second on {hz} Hz, up to {shake} ms late, {how}: {:.1} seen, {:.1} % uneven, {:.0} ms",
                seen.rate,
                seen.uneven * 100.,
                seen.delay
            );
        }
        assert!(after.rate > fps * 0.98, "{fps} on {hz}: {}", after.rate);
        assert!(after.uneven < 0.08, "{fps} on {hz}: {}", after.uneven);
        assert!(after.uneven < before.uneven || before.uneven < 0.01);
        assert!(after.delay < before.delay + 40.);
    }
}

/// A stream that comes evenly waits for nothing, one with a late picture now
/// and then for no more than it needs, and none for longer than [WAIT].
#[test]
fn a_picture_waits_no_longer_than_the_stream_needs() {
    let mut pace = Pace::new();
    let zero = pace.began;
    let ms = Duration::from_millis;
    // The sender's clock is far ahead of this one.
    let taken = |n: u64| 5_000_000_000 + n * 20_000;
    for n in 0..100 {
        let came = zero + ms(30 + n * 20);
        assert_eq!(pace.due(taken(n), came), came);
    }
    // One in ten comes 10 ms late: the others wait for it.
    for n in 100..200 {
        let late = if n % 10 == 0 { 10 } else { 0 };
        pace.due(taken(n), zero + ms(30 + n * 20 + late));
    }
    let came = zero + ms(30 + 200 * 20);
    assert_eq!(pace.due(taken(200), came), came + ms(10));
    // It stood still for a second, and everything came at once.
    for n in 201..250 {
        let came = zero + ms(6_000);
        assert!(pace.due(taken(n), came) <= came + WAIT);
    }
    for n in 250..300 {
        let came = zero + ms(6_000 + (n - 250) * 20);
        assert!(pace.due(taken(n), came) <= came + WAIT);
    }
    // The sender's clock starts over.
    for n in 0..100 {
        let came = zero + ms(9_000 + n * 20);
        assert!(pace.due(n * 20_000, came) <= came + WAIT);
    }
    let came = zero + ms(9_000 + 100 * 20);
    assert_eq!(pace.due(100 * 20_000, came), came);
}

#[test]
fn a_window_draws_each_picture_in_its_turn() {
    let start = Instant::now();
    let at = |ms| start + Duration::from_millis(ms);
    let pictures: Vec<_> = (0..8).map(|n| picture(Some(at(100 + n * 17)))).collect();
    let mut reel = Reel::new(pictures[0].clone());
    let shows = |reel: &Reel, n: usize| reel.shown() == &pictures[n];
    // The first shows whatever its time is, and nothing is waited for.
    assert!(shows(&reel, 0) && reel.next().is_none() && !reel.turn(at(50)));
    reel.put(pictures[1].clone());
    reel.put(pictures[2].clone());
    assert_eq!(reel.next(), Some(at(117)));
    assert!(!reel.turn(at(116)) && shows(&reel, 0));
    assert!(reel.turn(at(117)) && shows(&reel, 1));
    assert_eq!(reel.next(), Some(at(134)));
    // Two are due: one a refresh, and the same in each window.
    reel.put(pictures[3].clone());
    assert!(reel.turn(at(152)) && shows(&reel, 2));
    assert!(!reel.turn(at(155)) && shows(&reel, 2));
    assert_eq!(reel.next(), Some(at(160)));
    assert!(reel.turn(at(168)) && shows(&reel, 3));
    // Nothing was drawn for a while: the last due shows, without the rest.
    for picture in &pictures[4..8] {
        reel.put(picture.clone());
    }
    assert!(reel.turn(at(900)) && shows(&reel, 7));
    assert!(reel.next().is_none());
    // One without a time shows at once, and nothing older after it.
    reel.put(picture(Some(at(950))));
    let own = picture(None);
    reel.put(own.clone());
    assert!(reel.shown() == &own && reel.next().is_none());
}
