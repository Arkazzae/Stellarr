use super::memory::{Key, Memory, Touch};
use super::*;
use std::{
    collections::VecDeque,
    sync::{Mutex, PoisonError},
    thread,
};

const RP: &str = "chat.example";

fn options(make: bool, ids: &[Vec<u8>]) -> Options {
    Options {
        rp: RP.into(),
        client: format!("{{\"made\":{make}}}").into_bytes(),
        ids: ids.to_vec(),
        user: make.then(|| User {
            id: vec![7; 16],
            name: "maja".into(),
            display: "Maja Test".into(),
        }),
        timeout: 20_000,
    }
}
/// Longer than anything here takes, on however busy a machine.
const LONG: Duration = Duration::from_secs(120);
fn watch() -> Watch {
    Watch {
        stop: Arc::default(),
        until: Instant::now() + LONG,
    }
}
fn with(
    keys: &[&Memory],
    options: &Options,
    pin: &str,
    consent: Option<u64>,
) -> Result<Value, Fail> {
    let wire = |key: &&Memory| Box::new((*key).clone()) as Box<dyn Wire>;
    let wires = keys.iter().map(wire).collect();
    run(wires, options, &Secret::new(pin.into()), consent, &watch())
}
fn go(key: &Memory, options: &Options, pin: &str) -> Result<Value, Fail> {
    with(&[key], options, pin, None)
}
fn signed(key: &Memory, options: &Options, answer: &Value) {
    assert!(key.key().signed(options, answer));
}
/// Names no key has.
fn others(count: usize, length: usize) -> Vec<Vec<u8>> {
    (0..count).map(|n| vec![n as u8; length]).collect()
}

#[test]
fn every_kind_of_key_enrols_and_signs_in() {
    for protocols in [vec![], vec![1], vec![2], vec![1, 2], vec![2, 1]] {
        for (tokens, reader, short) in [
            (true, false, false),
            (false, false, true),
            (true, true, true),
            (false, true, false),
        ] {
            let key = Memory::new(Key {
                tokens,
                reader: reader.then_some(0),
                short,
                protocols: protocols.clone(),
                ..if tokens { Key::new() } else { Key::older() }
            });
            let pin = if reader { "" } else { "2580" };
            let make = options(true, &[]);
            let made = go(&key, &make, pin).unwrap();
            let ids = key.key().ids();
            assert_eq!(made["id"], B64.encode(&ids[0]));
            let object = made["response"]["attestationObject"].as_str().unwrap();
            let object = B64.decode(object.as_bytes()).unwrap();
            // Neither the key's own attestation nor its model.
            assert!(!object.windows(6).any(|part| part == b"packed"));
            assert!(!object.windows(16).any(|part| part == [5; 16]));

            for list in [&[][..], &ids[..]] {
                let sign = options(false, list);
                signed(&key, &sign, &go(&key, &sign, pin).unwrap());
            }
            // One token for one use, and the kind that says for what if the
            // key has it. A finger needs none before CTAP 2.1.
            let task = match (tokens, reader) {
                (true, false) => &[1, 2, 9][..],
                (false, false) => &[1, 2, 5],
                (true, true) => &[2, 6],
                (false, true) => &[],
            };
            assert_eq!(key.key().tasks(), task.repeat(3));
            assert_eq!(key.key().tries, 8);
            assert_eq!(key.key().astray, 0);
        }
    }
}

#[test]
fn a_wrong_pin_counts_and_the_last_try_waits_for_a_yes() {
    let key = Memory::new(Key::new());
    let make = options(true, &[]);
    let sent = || key.key().tasks().iter().filter(|task| **task == 9).count();
    for (tries, says) in [
        (7, Fail::Mend(LEFT[5])),
        (6, Fail::Mend(LEFT[4])),
        (5, Fail::Mend(REPLUG)),
    ] {
        assert_eq!(go(&key, &make, "1111"), Err(says));
        assert_eq!(key.key().tries, tries);
    }
    // Until it is plugged in again no PIN is sent, not even the right one.
    assert_eq!(go(&key, &make, "2580"), Err(Fail::Mend(REPLUG)));
    assert_eq!(sent(), 3);
    key.replug(2);
    // The one that leaves a single try says what the next would do.
    let last = Fail::LastTry(LAST, 1);
    assert_eq!(go(&key, &make, "1111"), Err(last));
    assert_eq!((sent(), key.key().tries), (4, 1));
    // No press is a yes by itself, nor one given for another key.
    for consent in [None, Some(2)] {
        let told = with(&[&key], &make, "2580", consent);
        assert_eq!(told, Err(last));
    }
    assert_eq!((sent(), key.key().tries), (4, 1));
    with(&[&key], &make, "2580", Some(1)).unwrap();
    assert_eq!(key.key().tries, 8);

    key.replug(1);
    let blocked = Err(Fail::Mend(BLOCKED));
    assert_eq!(with(&[&key], &make, "1111", Some(1)), blocked);
    let before = sent();
    assert_eq!(with(&[&key], &make, "2580", Some(1)), blocked);
    assert_eq!(sent(), before);
}

#[test]
fn a_pin_that_cannot_be_right_is_not_sent() {
    for (pin, change, least) in [
        ("258", false, None),
        ("2580", true, None),
        ("2580", false, Some(6)),
        (&"2".repeat(64), false, None),
        ("", false, None),
    ] {
        let key = Memory::new(Key {
            change,
            least,
            ..Key::new()
        });
        let fail = go(&key, &options(true, &[]), pin).unwrap_err();
        assert!(matches!(fail, Fail::Mend(_)));
        assert_eq!(fail == Fail::Mend(CHANGE), change);
        assert_eq!(fail == Fail::Mend(NEEDED), pin.is_empty());
        let key = key.key();
        assert_eq!((key.heard.len(), key.tries), (1, 8));
    }
    // The key finds out by itself as well.
    let key = Memory::new(Key::new());
    key.key().twist = Some(Box::new(|command, answer| {
        if command == 6 {
            *answer = vec![0x37];
        }
    }));
    let told = go(&key, &options(true, &[]), "2580");
    assert_eq!(told, Err(Fail::Mend(CHANGE)));

    // Letters as the key has them, whatever way they were typed.
    let key = Memory::new(Key {
        pin: "żółw",
        ..Key::new()
    });
    go(&key, &options(true, &[]), "z\u{307}o\u{301}łw").unwrap();
}

#[test]
fn a_key_without_a_pin_and_one_with_a_reader_say_what_they_need() {
    let make = options(true, &[]);
    for pins in [true, false] {
        for typed in ["", "2580"] {
            let key = Memory::new(Key {
                pins,
                pin: "",
                ..Key::new()
            });
            assert_eq!(go(&key, &make, typed), Err(Fail::Mend(UNSET)));
            assert_eq!(key.key().heard.len(), 1);
        }
    }
    for tokens in [true, false] {
        for (finger, says) in [(0x3f, FINGER), (0x3c, NO_FINGER)] {
            let key = Memory::new(Key {
                tokens,
                reader: Some(finger),
                ..Key::new()
            });
            assert_eq!(go(&key, &make, ""), Err(Fail::Mend(says)));
            // The PIN still opens it.
            go(&key, &make, "2580").unwrap();
        }
    }
}

#[test]
fn long_lists_are_looked_through_without_a_touch() {
    for older in [false, true] {
        for hides in [false, true] {
            let key = Memory::new(Key {
                hides,
                ..if older { Key::older() } else { Key::new() }
            });
            go(&key, &options(true, &[]), "2580").unwrap();
            let known = key.key().ids().remove(0);
            for place in [0, 9, 20] {
                let mut ids = others(20, 48);
                ids.insert(place, known.clone());
                key.key().heard.clear();
                let sign = options(false, &ids);
                signed(&key, &sign, &go(&key, &sign, "2580").unwrap());
                // Eight at once, or one from a key that names no number. The
                // last question is the one with a touch.
                let looks = if older { place + 1 } else { place / 8 + 1 };
                assert_eq!(key.key().asked(2), looks + 1);
                // The same key is not added twice.
                let again = go(&key, &options(true, &ids), "2580");
                assert_eq!(again, Err(Fail::Mend(ADDED)));
                assert_eq!(key.key().ids().len(), 1);
            }
            // None of them: nothing to touch it for, or a free place.
            key.key().heard.clear();
            let none = go(&key, &options(false, &others(20, 48)), "2580");
            assert_eq!(none, Err(Fail::Mend(NOTHING)));
            go(&key, &options(true, &others(20, 48)), "2580").unwrap();
            assert_eq!(key.key().ids().len(), 2);
        }
    }
    // What fits at once is sent at once.
    let key = Memory::new(Key::new());
    go(&key, &options(true, &others(8, 48)), "2580").unwrap();
    let ids = key.key().ids();
    go(&key, &options(false, &ids), "2580").unwrap();
    assert_eq!(key.key().asked(2), 1);
}

#[test]
fn parts_keep_to_what_a_key_takes() {
    // A name longer than the key's own is another key's.
    let key = Memory::new(Key {
        name: Some(48),
        ..Key::new()
    });
    let long = options(false, &others(4, 49));
    assert_eq!(go(&key, &long, "2580"), Err(Fail::Mend(NOTHING)));
    assert_eq!(key.key().asked(2), 0);
    // Few enough, yet too long together: the key refuses a request over its
    // size, so the parts were within it.
    let key = Memory::new(Key {
        message: Some(1024),
        names: 128,
        ..Key::new()
    });
    go(&key, &options(true, &others(8, 128)), "2580").unwrap();
    let ids = [others(7, 128), key.key().ids()].concat();
    let sign = options(false, &ids);
    signed(&key, &sign, &go(&key, &sign, "2580").unwrap());
    assert!(key.key().asked(2) > 3);
}

#[test]
fn only_the_touched_of_two_keys_gets_the_pin() {
    let make = options(true, &[]);
    let two = |older: bool, other: Touch| {
        let kind = || if older { Key::older() } else { Key::new() };
        let left = Memory::new(Key {
            touch: other,
            ..kind()
        });
        let right = Memory::new(Key {
            number: 2,
            pin: "1590",
            ..kind()
        });
        (left, right)
    };
    for older in [false, true] {
        let (left, right) = two(older, Touch::Never);
        for keys in [[&left, &right], [&right, &left]] {
            with(&keys, &make, "1590", None).unwrap();
        }
        assert_eq!(right.key().ids().len(), 2);
        assert_eq!(left.key().ids().len(), 0);
        assert!(left.key().tasks().is_empty());
        // It stopped blinking each time.
        assert_eq!(left.key().cancelled, 2);
        // A wrong PIN takes a try of the touched one only.
        let wrong = with(&[&left, &right], &make, "2580", None);
        assert_eq!(wrong, Err(Fail::Mend(LEFT[5])));
        assert_eq!((left.key().tries, right.key().tries), (8, 7));
        // A yes for one is none for the other.
        right.replug(1);
        let last = with(&[&left, &right], &make, "1590", Some(1));
        assert_eq!(last, Err(Fail::LastTry(LAST, 2)));
    }
    // One that is busy may be the one meant, so the other waits for a touch.
    let (left, right) = two(false, Touch::Never);
    left.key().away = (1000, 6);
    with(&[&left, &right], &make, "1590", None).unwrap();
    assert_eq!(right.key().asked(11), 1);
    // One that knows no FIDO2 is not.
    left.key().speaks = false;
    with(&[&left, &right], &make, "1590", None).unwrap();
    assert_eq!(right.key().asked(11), 1);
    // One that tires of waiting blinks again.
    let (left, right) = two(false, Touch::Never);
    let mut tired = 2;
    right.key().twist = Some(Box::new(move |command, answer| {
        if command == 11 && tired > 0 {
            tired -= 1;
            *answer = vec![0x2f];
        }
    }));
    with(&[&left, &right], &make, "1590", None).unwrap();
    assert_eq!(right.key().asked(11), 3);
}

fn blinking(reader: bool) -> Memory {
    Memory::new(Key {
        touch: Touch::Never,
        reader: reader.then_some(0),
        ..Key::new()
    })
}
/// Waits until all the keys wait for a touch, or the ceremony is over.
fn blink<T>(all: &[Memory], run: &thread::ScopedJoinHandle<T>) -> bool {
    loop {
        if all.iter().all(|key| key.key().waits.is_some()) {
            return true;
        }
        if run.is_finished() {
            return false;
        }
        thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn a_key_is_let_go_when_it_is_no_longer_wanted() {
    let make = options(true, &[]);
    // The last waits for a finger before it gives out a token.
    for (keys, reader) in [(1, false), (2, false), (1, true)] {
        let pin = if reader { "" } else { "2580" };
        for stopped in [true, false] {
            // How soon the time runs out. A machine may take longer than that
            // to get as far as the touch, so the time grows until it does not.
            let mut time = if stopped { LONG } else { Duration::ZERO };
            loop {
                let all: Vec<_> = (0..keys).map(|_| blinking(reader)).collect();
                let watch = Watch {
                    until: Instant::now() + time,
                    ..watch()
                };
                let (blinked, ended) = thread::scope(|scope| {
                    let run = scope.spawn(|| {
                        let wire = |key: &Memory| Box::new(key.clone()) as Box<dyn Wire>;
                        let wires = all.iter().map(wire).collect();
                        run(wires, &make, &Secret::new(pin.into()), None, &watch)
                    });
                    let blinked = blink(&all, &run) && !watch.over();
                    if stopped {
                        watch.stop.store(true, Ordering::Relaxed);
                    }
                    (blinked, run.join().unwrap())
                });
                assert_eq!(ended, Err(Fail::End(CLOSED)));
                for key in &all {
                    // Wherever it was, it is left with nothing to do, so a
                    // touch now means nothing.
                    assert!(key.key().waits.is_none());
                    assert!(!blinked || key.key().cancelled == 1);
                    key.key().touch = Touch::After(0);
                    let mut wire = key.clone();
                    while let Ok(Some(_)) = wire.take(Duration::ZERO) {}
                    assert!(key.key().ids().is_empty());
                }
                if blinked {
                    break;
                }
                time = (2 * time).max(Duration::from_millis(1));
            }
        }
    }
    // Given up while the key has another request, the PIN's among them: it is
    // told so, and asked for nothing more.
    for (before, tasks) in [&[][..], &[1], &[1, 2], &[1, 2, 9]].iter().enumerate() {
        let (key, watch) = (blinking(false), watch());
        let stop = watch.stop.clone();
        let mut heard = 0;
        key.key().twist = Some(Box::new(move |_, _| {
            stop.fetch_or(heard == before, Ordering::Relaxed);
            heard += 1;
        }));
        let wires: Vec<Box<dyn Wire>> = vec![Box::new(key.clone())];
        let ended = run(wires, &make, &Secret::new("2580".into()), None, &watch);
        assert_eq!(ended, Err(Fail::End(CLOSED)));
        let key = key.key();
        assert_eq!(key.tasks(), *tasks);
        assert_eq!((key.heard.len(), key.cancelled), (before + 1, 1));
    }
    // The app ends: it waits for the key, and no longer than that.
    let _quitting = QUITTING.lock().unwrap_or_else(PoisonError::into_inner);
    let key = [blinking(false)];
    let started = Instant::now();
    thread::scope(|scope| {
        let run = scope.spawn(|| {
            let watch = watch();
            let _work = at_work::AtWork::new(&watch);
            let wires: Vec<Box<dyn Wire>> = vec![Box::new(key[0].clone())];
            let ended = run(wires, &make, &Secret::new("2580".into()), None, &watch);
            assert_eq!(ended, Err(Fail::End(CLOSED)));
        });
        assert!(blink(&key, &run));
        at_work::let_security_keys_go(LONG);
        assert_eq!(key[0].key().cancelled, 1);
        at_work::let_security_keys_go(LONG);
    });
    assert!(started.elapsed() < LONG);
    // Pulled out while it blinks.
    let key = [blinking(false)];
    let gone = thread::scope(|scope| {
        let run = scope.spawn(|| go(&key[0], &make, "2580"));
        assert!(blink(&key, &run));
        key[0].key().gone = true;
        run.join().unwrap()
    });
    assert_eq!(gone, Err(Fail::Mend(UNPLUGGED)));
}

#[test]
fn another_program_at_the_key_is_waited_for() {
    let make = options(true, &[]);
    for (away, says) in [
        ((5, 6), Ok(())),
        ((1000, 6), Err(Fail::Mend(BUSY))),
        // Reports lost on the way are sent once more.
        ((1, 4), Ok(())),
        ((1, 5), Ok(())),
        ((2, 4), Err(Fail::Mend(BROKEN))),
        ((1, 0x7f), Err(Fail::Mend(BROKEN))),
    ] {
        let key = Memory::new(Key { away, ..Key::new() });
        assert_eq!(go(&key, &make, "2580").map(drop), says, "{away:?}");
        assert_eq!(key.key().tries, 8);
    }
    // What the key tells others, before and amid what it tells us.
    let key = Memory::new(Key::new());
    key.key().bend = Some(Box::new(|reports| {
        let mut theirs = reports[0];
        theirs[..4].copy_from_slice(&[0, 0, 0, 9]);
        let mut named = [0; 64];
        named[..7].copy_from_slice(&[0xff, 0xff, 0xff, 0xff, 0x86, 0, 17]);
        named[7..24].fill(1);
        for at in (0..=reports.len().min(2)).rev() {
            reports.insert(at, theirs);
            reports.insert(at, named);
        }
    }));
    go(&key, &make, "2580").unwrap();
}

/// Held by a test in which the app ends: that lets go of every key there is.
static QUITTING: Mutex<()> = Mutex::new(());

/// How a ceremony ends as a key hands over one of its answers, and what is
/// sent to any key after that.
struct Ending {
    /// How many answers are taken before that one.
    left: usize,
    end: Box<dyn Fn() + Send>,
    ended: bool,
    after: Vec<u8>,
}
struct Ended(Memory, Arc<Mutex<Ending>>);
impl Wire for Ended {
    fn id(&self) -> u64 {
        self.0.id()
    }
    fn send(&mut self, report: &[u8; 64]) -> Result<(), Lost> {
        let mut ending = self.1.lock().unwrap();
        if ending.ended {
            ending.after.push(report[4]);
        }
        self.0.send(report)
    }
    fn take(&mut self, wait: Duration) -> Result<Option<[u8; 64]>, Lost> {
        let report = self.0.take(wait)?;
        // The last part of an answer, not a word that the key still waits.
        let whole = report.is_some_and(|report| report[4] != 0xbb);
        if whole && self.0.key().out.is_empty() {
            let mut ending = self.1.lock().unwrap();
            match ending.left.checked_sub(1) {
                Some(left) => ending.left = left,
                None if ending.ended => {}
                None => {
                    (ending.end)();
                    ending.ended = true;
                }
            }
        }
        Ok(report)
    }
}

#[test]
fn a_ceremony_that_is_over_sends_nothing_but_a_cancel() {
    let _quitting = QUITTING.lock().unwrap_or_else(PoisonError::into_inner);
    // Runs one that ends as answer number `at` is there. Says how it went, if
    // it got that far before `time` ran out.
    let ends = |keys: &[Memory], options: &Options, at: usize, how: &str, time: Duration| {
        let until = Instant::now() + time;
        let watch = Watch { until, ..watch() };
        let stop = watch.stop.clone();
        let end: Box<dyn Fn() + Send> = match how {
            "given up" => Box::new(move || stop.store(true, Ordering::Relaxed)),
            "quit" => Box::new(|| at_work::let_security_keys_go(Duration::ZERO)),
            _ => Box::new(move || {
                while Instant::now() < until {
                    thread::sleep(Duration::from_millis(1));
                }
            }),
        };
        let ending = Arc::new(Mutex::new(Ending {
            left: at,
            end,
            ended: false,
            after: Vec::new(),
        }));
        let wire = |key: &Memory| Box::new(Ended(key.clone(), ending.clone())) as Box<dyn Wire>;
        let wires = keys.iter().map(wire).collect();
        let _work = at_work::AtWork::new(&watch);
        let said = run(wires, options, &Secret::new("2580".into()), None, &watch);
        let ending = ending.lock().unwrap();
        // A cancel is all that is ever sent then.
        assert!(ending.after.iter().all(|sent| *sent == 0x91), "{how}, {at}");
        ending.ended.then_some(said)
    };
    let make = options(true, &[]);

    // One key, as far as its answer to the PIN: a channel, what it is, its
    // tries, its half of the secret, and that.
    let tasks = [&[][..], &[], &[1], &[1, 2], &[1, 2, 9]];
    for how in ["given up", "quit", "out of time"] {
        let mut time = if how == "out of time" {
            Duration::from_millis(1)
        } else {
            LONG
        };
        for (at, tasks) in tasks.iter().enumerate() {
            let key = loop {
                // With a wrong PIN, which would take a try.
                let key = Memory::new(Key {
                    pin: "1590",
                    ..Key::new()
                });
                let said = ends(std::slice::from_ref(&key), &make, at, how, time);
                if let Some(said) = said {
                    assert_eq!(said, Err(Fail::End(CLOSED)), "{how}, {at}");
                    break key;
                }
                // The machine took longer than that to get there.
                assert_eq!(how, "out of time");
                time *= 2;
            };
            assert_eq!(key.key().tasks(), *tasks, "{how}, {at}");
            assert_eq!(key.key().tries, if at < 4 { 8 } else { 7 });
        }
    }

    // Two keys, one of which tires of waiting and is asked again; one that is
    // busy at first; and a list it takes in parts.
    let two = || {
        let right = Memory::new(Key {
            number: 2,
            ..Key::new()
        });
        let mut tired = true;
        right.key().twist = Some(Box::new(move |command, answer| {
            if command == 11 && std::mem::take(&mut tired) {
                *answer = vec![0x2f];
            }
        }));
        (vec![blinking(false), right], make.clone())
    };
    let busy = || {
        let away = (3, 6);
        (vec![Memory::new(Key { away, ..Key::new() })], make.clone())
    };
    let long = || {
        let key = Memory::new(Key::new());
        go(&key, &make, "2580").unwrap();
        let ids = [others(20, 48), key.key().ids()].concat();
        (vec![key], options(false, &ids))
    };
    for (kind, last) in [("two", 10), ("busy", 8), ("long", 8)] {
        let new = || match kind {
            "two" => two(),
            "busy" => busy(),
            _ => long(),
        };
        for at in 0..last {
            let (keys, options) = new();
            let said = ends(&keys, &options, at, "given up", LONG);
            assert_eq!(said, Some(Err(Fail::End(CLOSED))), "{kind}, {at}");
            assert!(keys.iter().all(|key| key.key().waits.is_none()));
        }
        // Its last answer is the one the server gets.
        let (keys, options) = new();
        let said = ends(&keys, &options, last, "given up", LONG);
        assert!(matches!(said, Some(Ok(_))), "{kind}: {said:?}");
    }
}

/// Held up for so long before it looks for the answer to each report.
struct Late(Memory, VecDeque<Duration>, Duration);
impl Wire for Late {
    fn id(&self) -> u64 {
        self.0.id()
    }
    fn send(&mut self, report: &[u8; 64]) -> Result<(), Lost> {
        self.2 = self.1.pop_front().unwrap_or_default();
        self.0.send(report)
    }
    fn take(&mut self, wait: Duration) -> Result<Option<[u8; 64]>, Lost> {
        thread::sleep(std::mem::take(&mut self.2));
        self.0.take(wait)
    }
}
#[test]
fn an_app_that_was_held_up_still_hears_the_key() {
    let key = Memory::new(Key::new());
    // Others were heard meanwhile, before the key's own word.
    key.key().bend = Some(Box::new(|reports| {
        let mut theirs = reports[0];
        theirs[..4].copy_from_slice(&[0, 0, 0, 9]);
        reports.insert(0, theirs);
    }));
    let late = [2 * channel::SOON, channel::SILENCE].map(|limit| limit + channel::TICK);
    let wires: Vec<Box<dyn Wire>> = vec![Box::new(Late(key, late.into(), Duration::ZERO))];
    let make = options(true, &[]);
    run(wires, &make, &Secret::new("2580".into()), None, &watch()).unwrap();
}

#[test]
fn a_key_that_makes_no_sense_ends_the_try() {
    let make = options(true, &[]);
    let bends: [fn(&mut Vec<[u8; 64]>); 7] = [
        // Not a word.
        |reports| reports.clear(),
        // Others talk for ever, and it does not.
        |reports| {
            for report in reports {
                report[3] ^= 1;
            }
        },
        // The start twice, a part missing, twice, or before the start.
        |reports| reports.insert(1, reports[0]),
        |reports| {
            reports.remove(1);
        },
        |reports| reports.insert(1, reports[1]),
        |reports| reports.swap(0, 1),
        // Longer than a message can be.
        |reports| reports[0][5..7].fill(0xff),
    ];
    for bend in bends {
        for command in [4, 6, 1] {
            let key = Memory::new(Key::new());
            // Only a long answer, the second of the PIN's among them.
            let on = Arc::new(AtomicBool::new(false));
            let armed = on.clone();
            key.key().bend = Some(Box::new(move |reports| {
                if armed.load(Ordering::Relaxed) && reports.len() > 1 {
                    bend(reports);
                }
            }));
            key.key().twist = Some(Box::new(move |asked, _| {
                on.store(asked == command, Ordering::Relaxed);
            }));
            assert_eq!(go(&key, &make, "2580"), Err(Fail::Mend(BROKEN)));
            assert_eq!(key.key().tries, 8);
        }
    }
    // Nothing at all, to anybody.
    let key = Memory::new(Key::new());
    key.key().bend = Some(Box::new(Vec::clear));
    assert_eq!(go(&key, &make, "2580"), Err(Fail::Mend(BROKEN)));
    // Two parts of one long name in the wrong order: all of it still reads as
    // an answer, with a name the key does not have.
    let key = Memory::new(Key {
        names: 300,
        name: Some(300),
        ..Key::new()
    });
    go(&key, &make, "2580").unwrap();
    key.key().bend = Some(Box::new(|reports| {
        if reports.len() > 5 {
            reports.swap(3, 4);
        }
    }));
    assert_eq!(go(&key, &make, "2580"), Err(Fail::Mend(BROKEN)));
}

#[test]
fn a_key_that_cannot_help_says_why() {
    let (make, sign) = (options(true, &[]), options(false, &[]));
    assert_eq!(with(&[], &make, "2580", None), Err(Fail::Mend(NO_KEY)));
    let says = |key: Key, options: &Options, why| {
        assert_eq!(go(&Memory::new(key), options, "2580"), Err(Fail::Mend(why)));
    };
    let deaf = Key {
        speaks: false,
        ..Key::new()
    };
    says(deaf, &make, OLD);
    let old = Key {
        versions: vec!["U2F_V2"],
        ..Key::new()
    };
    says(old, &make, OLD);
    let keepless = Key {
        keeps: false,
        ..Key::new()
    };
    says(keepless, &make, UNFIT);
    let full = Key {
        room: 0,
        ..Key::new()
    };
    says(full, &make, FULL);
    says(Key::new(), &sign, NOTHING);
    says(Key::new(), &options(false, &others(3, 48)), NOTHING);

    // Two accounts on one key: no list of them yet.
    let key = Memory::new(Key::new());
    go(&key, &make, "2580").unwrap();
    go(&key, &make, "2580").unwrap();
    assert_eq!(go(&key, &sign, "2580"), Err(Fail::End(SEVERAL)));
    let ids = key.key().ids();
    let second = options(false, &ids);
    signed(&key, &second, &go(&key, &second, "2580").unwrap());
    // Refused on the key, or not touched for as long as it waits.
    for status in [0x27, 0x2f, 0x3a] {
        key.key().twist = Some(Box::new(move |command, answer| {
            if command == 1 {
                *answer = vec![status];
            }
        }));
        assert_eq!(go(&key, &make, "2580"), Err(Fail::End(CLOSED)));
    }
}

/// The answers of one ceremony, as the key gave them.
fn heard(key: &Memory, options: &Options) -> Vec<(u8, Vec<u8>)> {
    let all = Arc::new(Mutex::new(Vec::new()));
    let keep = all.clone();
    key.key().twist = Some(Box::new(move |command, answer| {
        keep.lock().unwrap().push((command, answer.clone()));
    }));
    go(key, options, "2580").unwrap();
    key.key().twist = None;
    let all = all.lock().unwrap();
    all.clone()
}

#[test]
fn an_answer_that_is_not_quite_right_is_not_passed_on() {
    let key = Memory::new(Key::new());
    let make = options(true, &[]);
    let made = heard(&key, &make);
    let ids = key.key().ids();
    let sign = options(false, &ids);
    let signed = heard(&key, &sign);
    let [(1, made)] = &made[made.len() - 1..] else {
        panic!("the credential comes last");
    };
    let [(2, signed)] = &signed[signed.len() - 1..] else {
        panic!("the signature comes last");
    };
    let find = |body: &[u8], part: &[u8]| {
        let at = body.windows(part.len()).position(|bytes| bytes == part);
        at.expect("part of the answer")
    };
    let site = digest(&SHA256, RP.as_bytes());
    let list = [&ids[0][..]];
    let none: &[&[u8]] = &[];
    for (options, body, list) in [(&make, &made[1..], none), (&sign, &signed[1..], &list[..])] {
        accept(options, list, body).unwrap();
        // Cut anywhere, or with something after it.
        for length in 0..body.len() {
            assert!(accept(options, list, &body[..length]).is_err(), "{length}");
        }
        assert!(accept(options, list, &[body, &[0]].concat()).is_err());
        let auth = find(body, site.as_ref());
        let with = |at: usize, byte: u8| {
            let mut other = body.to_vec();
            other[at] = byte;
            accept(options, list, &other)
        };
        // Another site, no touch, no owner.
        assert_eq!(with(auth, body[auth] ^ 1), Err(Fail::End(REJECTED)));
        for without in [1, 4] {
            let flags = body[auth + 32] & !without;
            assert_eq!(with(auth + 32, flags), Err(Fail::End(REJECTED)));
        }
        // No byte brings it down, whatever it turns into.
        for (at, was) in body.iter().enumerate() {
            for byte in [0, 1, 0x18, 0x5a, 0x7f, 0x80, 0xa1, 0xbb, 0xff, was ^ 1] {
                let _ = with(at, byte);
            }
        }
    }
    // An algorithm other than the one asked for: -8 in place of -7.
    let at = find(&made[1..], &[1, 2, 3, 0x26, 0x20]);
    let mut other = made[1..].to_vec();
    other[at + 3] = 0x27;
    assert_eq!(accept(&make, &[], &other), Err(Fail::Mend(UNFIT)));
    // A credential that was not asked for.
    let mut other = signed[1..].to_vec();
    let at = find(&other, &ids[0]);
    other[at] ^= 1;
    assert_eq!(accept(&sign, &list, &other), Err(Fail::End(REJECTED)));
}

#[test]
fn no_word_of_a_key_brings_the_client_down() {
    // One byte of each answer changed in turn, over whole ceremonies.
    let key = Memory::new(Key::new());
    go(&key, &options(true, &[]), "2580").unwrap();
    let sign = options(false, &key.key().ids());
    let all = heard(&key, &sign);
    for (turn, (_, answer)) in all.iter().enumerate() {
        for at in 0..answer.len() {
            for byte in [0, 0x5b, 0xff, answer[at] ^ 1] {
                let mut left = turn;
                key.key().twist = Some(Box::new(move |_, answer| {
                    // A signature's length changes from one to the next.
                    if let (0, Some(changed)) = (left, answer.get_mut(at)) {
                        *changed = byte;
                    }
                    left = left.wrapping_sub(1);
                }));
                let _ = go(&key, &sign, "2580");
                key.replug(8);
            }
        }
    }
    // An answer without even a status.
    for turn in 0..all.len() {
        let mut left = turn;
        key.key().twist = Some(Box::new(move |_, answer| {
            if left == 0 {
                answer.clear();
            }
            left = left.wrapping_sub(1);
        }));
        assert_eq!(go(&key, &sign, "2580"), Err(Fail::Mend(BROKEN)));
    }
}

#[test]
fn a_long_name_is_cut_between_letters() {
    let key = Memory::new(Key::new());
    let mut make = options(true, &[]);
    let user = make.user.as_mut().unwrap();
    user.name = "ż".repeat(100);
    user.display = format!("a{}", "ż".repeat(100));
    go(&key, &make, "2580").unwrap();
    let key = key.key();
    let request = key.heard.iter().find(|request| request[0] == 1).unwrap();
    let user = item(&request[1..]).unwrap().at(3).unwrap();
    let said = |name| user.named(name).unwrap().text().unwrap();
    assert_eq!(said("name"), "ż".repeat(32));
    assert_eq!(said("displayName"), format!("a{}", "ż".repeat(31)));
}
