use super::*;
use crate::media::{
    Source,
    serve::{FAST, Line, Served, until},
};
use std::thread;

/// Bytes that say where in the file they are.
fn body(size: usize) -> Vec<u8> {
    let place = |at: usize| (at as u32 / 4).to_le_bytes()[at % 4];
    (0..size).map(place).collect()
}
fn sound(served: &Served) -> Reading {
    match served.press("audio/ogg") {
        Ok(Source::Coming(file)) => file,
        other => panic!("{other:?}"),
    }
}
fn patient() -> Arc<AtomicBool> {
    Arc::new(AtomicBool::new(true))
}
fn read(reader: &mut Reader, at: u64, len: usize) -> io::Result<Vec<u8>> {
    reader.seek(SeekFrom::Start(at))?;
    let mut bytes = vec![0; len];
    reader.read_exact(&mut bytes)?;
    Ok(bytes)
}
/// A line on which a file of 4 MB takes 8 s.
const SLOW: Line = Line {
    rate: Some(500_000),
    ..FAST
};
const SIZE: usize = 4_000_000;
/// One whose answers take their time as well, so that a wait is seen.
const FAR: Line = Line {
    wait: Duration::from_millis(500),
    ..SLOW
};

#[test]
fn what_came_joins_what_is_here() {
    let mut held = Vec::new();
    for new in [10..20, 40..50, 0..0, 20..25, 60..70, 80..90] {
        add(&mut held, new);
    }
    assert_eq!(held, [10..25, 40..50, 60..70, 80..90]);
    add(&mut held, 22..45);
    assert_eq!(held, [10..50, 60..70, 80..90]);
    assert_eq!(
        [0, 10, 49, 50, 65, 95].map(|at| run(&held, at)),
        [0, 50, 50, 50, 70, 95]
    );
    add(&mut held, 0..61);
    assert_eq!(held, [0..70, 80..90]);
}

#[test]
fn a_part_is_taken_only_when_it_is_of_this_file() {
    assert_eq!(part("bytes 5-9/10", 10), Some(5..10));
    assert_eq!(part("bytes 5-9/*", 10), Some(5..10));
    for wrong in [
        "bytes 5-9/11",
        "bytes 5-10/10",
        "bytes 9-5/10",
        "bytes */10",
        "bytes 5-18446744073709551615/10",
        "5-9/10",
        "",
    ] {
        assert_eq!(part(wrong, 10), None, "{wrong}");
    }
}

#[test]
fn a_file_is_read_while_it_comes_and_ends_up_whole() {
    let all = body(1_000_000);
    let served = Served::new(all.clone(), SLOW);
    let file = sound(&served);
    let mut reader = file.reader(patient());
    assert_eq!(read(&mut reader, 0, 1000).unwrap(), all[..1000]);
    assert!(!file.whole(), "it began before the end came");
    assert_eq!(file.bytes().unwrap(), all);
    assert!(file.whole() && file.lasts() && file.fault().is_none());
    assert_eq!(served.asked(), [0], "one answer is enough");
    let mut rest = Vec::new();
    reader.seek(SeekFrom::End(-10)).unwrap();
    assert_eq!(reader.read_to_end(&mut rest).unwrap(), 10);
    reader.seek(SeekFrom::Start(2_000_000)).unwrap();
    assert_eq!(
        reader.read(&mut [0; 10]).unwrap(),
        0,
        "nothing past the end"
    );
}

#[test]
fn a_place_far_ahead_is_fetched_at_once_and_the_rest_afterwards() {
    let all = body(SIZE);
    let served = Served::new(all.clone(), SLOW);
    let file = sound(&served);
    let mut reader = file.reader(patient());
    let started = Instant::now();
    let far = 3_000_000;
    assert_eq!(
        read(&mut reader, far as u64, 50_000).unwrap(),
        all[far..far + 50_000]
    );
    // Everything up to there takes six seconds.
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(served.asked(), [0, far as u64]);
    // A little further on it waits for what is coming anyway.
    let near = far + 200_000;
    assert_eq!(
        read(&mut reader, near as u64, 100).unwrap(),
        all[near..near + 100]
    );
    assert_eq!(served.asked().len(), 2);
    assert_eq!(file.bytes().unwrap(), all);
    assert!(
        served.sent() < SIZE as u64 + 600_000,
        "{} sent",
        served.sent()
    );
}

#[test]
fn two_readers_far_apart_both_get_on() {
    let all = body(SIZE);
    let served = Served::new(all.clone(), SLOW);
    let file = sound(&served);
    let ends: Vec<_> = [500_000, 3_000_000]
        .map(|at| {
            let mut reader = file.reader(patient());
            thread::spawn(move || read(&mut reader, at, 400_000).unwrap())
        })
        .into_iter()
        .map(|job| job.join().unwrap())
        .collect();
    assert!(ends[0] == all[500_000..900_000] && ends[1] == all[3_000_000..3_400_000]);
    assert!(served.asked().len() < 12, "{:?}", served.asked());
}

#[test]
fn a_server_that_gives_no_parts_is_read_from_the_beginning() {
    let all = body(1_000_000);
    let line = Line {
        parts: false,
        ..SLOW
    };
    let served = Served::new(all.clone(), line);
    let file = sound(&served);
    let mut reader = file.reader(patient());
    assert_eq!(
        read(&mut reader, 900_000, 100).unwrap(),
        all[900_000..900_100]
    );
    assert_eq!(served.asked(), [0]);
    // Broken off, it comes again from the beginning.
    let served = Served::new(all.clone(), line);
    served.breaks_after(300_000);
    assert_eq!(sound(&served).bytes().unwrap(), all);
    assert_eq!(served.asked(), [0, 0]);
}

#[test]
fn a_broken_connection_goes_on_from_where_it_broke() {
    let all = body(1_000_000);
    let served = Served::new(all.clone(), FAST);
    served.breaks_after(400_000);
    let file = sound(&served);
    assert_eq!(file.bytes().unwrap(), all);
    let asked = served.asked();
    assert_eq!(asked[0], 0);
    assert!(
        asked.len() == 2 && asked[1] > 0 && asked[1] <= 400_000,
        "{asked:?}"
    );
}

#[test]
fn a_lost_connection_is_told_and_the_next_player_goes_on() {
    let all = body(1_000_000);
    let served = Served::new(all.clone(), SLOW);
    let file = sound(&served);
    let first = file.player();
    let mut reader = first.reading().reader(patient());
    assert_eq!(read(&mut reader, 0, 100_000).unwrap(), all[..100_000]);
    served.down(true);
    let lost = read(&mut reader, 900_000, 100);
    assert_eq!(lost.unwrap_err().kind(), io::ErrorKind::ConnectionAborted);
    assert_eq!(first.reading().broke(), Some(NETWORK));
    assert!(file.lasts() && !file.whole());
    drop(first);
    served.down(false);
    let next = file.player();
    assert!(next.reading().broke().is_none());
    let mut reader = next.reading().reader(patient());
    assert_eq!(read(&mut reader, 0, 100).unwrap(), all[..100]);
    assert_eq!(file.bytes().unwrap(), all);
    assert_eq!(served.asked().iter().filter(|at| **at == 0).count(), 1);
}

#[test]
fn another_file_in_its_place_is_refused_for_good() {
    let served = Served::new(body(1000), FAST);
    served.says(2000);
    assert_eq!(served.press("audio/ogg").err(), Some(INCOMPLETE));
    // Also when it changes on the way.
    let served = Served::new(body(1_000_000), SLOW);
    let file = sound(&served);
    served.says(2_000_000);
    let mut reader = file.reader(patient());
    assert!(read(&mut reader, 900_000, 100).is_err());
    assert_eq!(file.fault(), Some(INCOMPLETE));
    assert!(!file.lasts());
    assert!(file.player().reading().fault().is_some(), "and stays so");
}

#[test]
fn an_impatient_reader_takes_what_is_here_and_waits_for_nothing() {
    let served = Served::new(body(1_000_000), SLOW);
    let file = sound(&served);
    let patience = Arc::new(AtomicBool::new(false));
    let mut reader = file.reader(patience.clone());
    until("nothing came", || file.here(0) > 10_000);
    read(&mut reader, 0, 10_000).unwrap();
    let early = read(&mut reader, 900_000, 100).unwrap_err();
    assert_eq!(early.kind(), io::ErrorKind::WouldBlock);
    assert_eq!(served.asked(), [0], "nor has it anything fetched");
    patience.store(true, Ordering::Release);
    read(&mut reader, 900_000, 100).unwrap();
}

#[test]
fn a_player_that_goes_ends_its_waits_and_the_last_one_the_fetching() {
    let served = Served::new(body(SIZE), FAR);
    let file = sound(&served);
    let halt = file.player();
    let mut reader = halt.reading().reader(patient());
    let waits = halt.reading().clone();
    let job = thread::spawn(move || read(&mut reader, 3_999_000, 1000));
    until("it does not wait", || waits.waits());
    assert!(!file.waits(), "only that player waits");
    drop(halt);
    assert!(job.join().unwrap().is_err());
    assert!(waits.stopped() && waits.broke().is_none());
    drop((file, waits));
    thread::sleep(Duration::from_millis(200));
    let sent = served.sent();
    thread::sleep(Duration::from_millis(300));
    assert!(served.sent() < sent + 50_000, "it is fetched for nobody");
}

#[test]
fn the_end_of_the_session_ends_the_waits() {
    let mut served = Served::new(body(SIZE), FAR);
    let file = sound(&served);
    let mut reader = file.reader(patient());
    let job = thread::spawn(move || read(&mut reader, 3_999_000, 1000));
    until("it does not wait", || file.waits());
    served.ends_the_session();
    assert!(job.join().unwrap().is_err());
    assert!(!file.lasts());
}

#[test]
fn a_film_comes_into_a_private_file() {
    let all = body(600_000);
    let served = Served::new(all.clone(), SLOW);
    let Ok(Source::Video(crate::voice::input::Input::Coming(film))) = served.press("video/mp4")
    else {
        panic!("no film")
    };
    assert!(film.spool().is_none(), "it is not whole yet");
    let mut reader = film.reader(patient());
    assert_eq!(read(&mut reader, 0, 5000).unwrap(), all[..5000]);
    assert_eq!(film.bytes().unwrap(), all);
    let path = film.spool().unwrap().path().to_path_buf();
    assert_eq!(std::fs::read(&path).unwrap(), all);
    drop((film, reader));
    until("the file stays behind", || !path.exists());
}
