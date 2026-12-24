//! Films as messages play them: from memory, and while they still come over
//! a slow line. All need FFmpeg, which the test machine lacks; CI has the
//! one of the packages.
use super::*;
use crate::{
    media::{
        Reading, Source,
        made::{self, Kind, Order, Track},
        serve::{FAST, Line, Served, until},
    },
    voice::{
        audio::{
            player,
            sound::tests::{near, tone},
        },
        video::{Matrix, encoded},
    },
};
use std::{
    collections::{HashSet, VecDeque},
    fmt::Write,
};
use str0m::format::Codec;

const SOUND: u32 = 16_000;

/// VP8 pictures of an FFmpeg test source, 24 a second, and a sound with
/// another tone in every second, in an MP4.
fn film(seconds: usize, order: Order) -> Vec<u8> {
    let frames = encoded(Codec::Vp8, "testsrc2=s=320x180:r=24", seconds * 24);
    assert_eq!(frames.len(), seconds * 24);
    let whole = frames.iter().zip(1..);
    let whole: Vec<u32> = whole
        .filter(|(f, _)| f[0] & 1 == 0)
        .map(|(_, n)| n)
        .collect();
    let pieces = frames.chunks(12);
    let pictures = Track {
        pieces: pieces.map(|p| (p.len() as u32, p.concat())).collect(),
        kind: Kind::Pictures {
            codec: *b"vp08",
            setup: vec![],
            size: (320, 180),
            rate: 24,
            sizes: frames.iter().map(|f| f.len() as u32).collect(),
            whole,
        },
    };
    let sound = made::sound(SOUND, &made::scale(SOUND, seconds));
    made::mp4(&[pictures, sound], order)
}
/// Two pictures in AV1 over and over, 24 a second, in an MP4. They are a
/// test stream of the Alliance for Open Media (av1-1-b8-01-size-226x226,
/// BSD-2-Clause).
fn av1(seconds: usize) -> Vec<u8> {
    let (frames, setup) = made::av1(include_bytes!("av1.ivf"));
    let sizes = frames.iter().map(|f| f.len() as u32);
    let count = seconds * 24;
    let pictures = Track {
        pieces: vec![(12, frames.concat().repeat(6)); seconds * 2],
        kind: Kind::Pictures {
            codec: *b"av01",
            setup,
            size: (226, 226),
            rate: 24,
            sizes: sizes.cycle().take(count).collect(),
            whole: (1..=count as u32).step_by(2).collect(),
        },
    };
    let sound = made::sound(SOUND, &made::scale(SOUND, seconds));
    made::mp4(&[pictures, sound], Order::default())
}
/// The same source as the first film's in Matroska, written by FFmpeg.
fn matroska(seconds: u32) -> Vec<u8> {
    let made = Spool::adopt(synthetic(&std::env::temp_dir(), seconds).unwrap());
    std::fs::read(made.path()).unwrap()
}
/// The film as a file on the disk, which FFmpeg reads by itself.
fn on_disk(bytes: &[u8]) -> Input {
    let (spool, mut file) = Spool::create().unwrap();
    std::io::Write::write_all(&mut file, bytes).unwrap();
    Input::File(Arc::new(spool))
}
fn press(served: &Served) -> Reading {
    match served.press("video/mp4") {
        Ok(Source::Video(Input::Coming(file))) => file,
        other => panic!("{other:?}"),
    }
}

/// What was seen and heard of a film.
#[derive(Default)]
struct Seen {
    /// When each picture was due and when it came.
    pictures: Vec<(f64, Instant)>,
    first: Option<Picture>,
    heard: Vec<Pair>,
    /// When the first sample came.
    sounded: Option<Instant>,
    /// The furthest the pictures and the sound were apart.
    apart: f64,
}
struct Show {
    player: Player,
    queue: Arc<Mutex<VecDeque<Pair>>>,
    from: f64,
    turned: Instant,
    seen: Seen,
}
impl Show {
    fn of(input: Input, from: f64) -> Self {
        let queue: Arc<Mutex<VecDeque<Pair>>> = Arc::default();
        let route = Some(Route::Held(queue.clone()));
        Self {
            player: Player::start(input, from, route, 1., (0, 0)).unwrap(),
            queue,
            from,
            turned: Instant::now(),
            seen: Seen::default(),
        }
    }
    /// One look at it: a speaker takes as much as it played since the last.
    fn look(&mut self) -> Option<ResultWire<()>> {
        if let Some(p) = self.player.picture() {
            self.seen.pictures.push((p.at, Instant::now()));
            self.seen.first.get_or_insert(p.picture);
        }
        let taken = (self.turned.elapsed().as_secs_f64() * 48_000.) as usize;
        self.turned = Instant::now();
        let mut queue = self.queue.lock().unwrap();
        let taken = taken.min(queue.len());
        self.seen.heard.extend(queue.drain(..taken));
        drop(queue);
        if taken > 0 {
            self.seen.sounded.get_or_insert_with(Instant::now);
        }
        if self.player.sounds() && self.seen.first.is_some() {
            let sound = self.from + self.seen.heard.len() as f64 / 48_000.;
            let apart = (self.player.position() - sound).abs();
            self.seen.apart = self.seen.apart.max(apart);
        }
        self.player.poll()
    }
    /// Plays until it ends or `enough` says so.
    #[track_caller]
    fn until(&mut self, mut enough: impl FnMut(&Seen) -> bool) -> Option<ResultWire<()>> {
        let started = Instant::now();
        loop {
            assert!(started.elapsed() < Duration::from_secs(60), "no end");
            if let Some(result) = self.look() {
                return Some(result);
            }
            if enough(&self.seen) {
                return None;
            }
            thread::sleep(Duration::from_millis(5));
        }
    }
    /// Plays a second of it.
    #[track_caller]
    fn second(&mut self) {
        let ended = self.until(|seen| seen.heard.len() >= 48_000 && seen.pictures.len() > 10);
        assert!(ended.is_none(), "{ended:?}");
    }
}
/// Whether the second heard first is the film's own `second`.
#[track_caller]
fn sounds(name: &str, heard: &[Pair], second: usize) {
    let hz = |second: usize| (400 + 20 * second) as f32;
    let heard = &heard[..heard.len().min(48_000)];
    near(name, tone(heard, 0, hz(second)), 0.3);
    near(name, tone(heard, 0, hz(second + 1)), 0.);
}
/// How much two pictures differ, of 255 at each point.
fn differ(a: &Picture, b: &Picture) -> f64 {
    assert_eq!((a.width(), a.height()), (b.width(), b.height()));
    let all = a.data().iter().zip(b.data().iter());
    all.map(|(a, b)| f64::from(a.abs_diff(*b))).sum::<f64>() / a.data().len() as f64
}

/// A film FFmpeg makes of its test source in Matroska, or WebM, as `args`
/// say.
fn made_of(source: &str, args: &[&str]) -> Input {
    let name = format!("made-{}.mkv", crate::new_message_id());
    let file = Spool::adopt(std::env::temp_dir().join(name));
    let mut cmd = command().unwrap();
    cmd.args(["-f", "lavfi", "-i", source, "-pix_fmt", "yuv420p"]);
    cmd.args(["-deadline", "realtime", "-cpu-used", "8", "-b:v", "2M"]);
    cmd.args(args).arg(file.path());
    assert!(cmd.status().unwrap().success(), "{source} {args:?}");
    Input::File(Arc::new(file))
}
/// The seconds of the pictures that were shown.
fn seconds(seen: &Seen) -> Vec<f64> {
    seen.pictures.iter().map(|(at, _)| *at).collect()
}

/// What this process keeps in the temporary folder.
fn temporary() -> HashSet<PathBuf> {
    let files = std::fs::read_dir(std::env::temp_dir()).unwrap();
    files.filter_map(|f| Some(f.ok()?.path())).collect()
}

#[test]
#[ignore = "optional system FFmpeg; synthetic file only"]
fn a_video_in_memory_plays_seeks_and_leaves_no_file() {
    let bytes: Arc<[u8]> = matroska(3).into();
    let before = temporary();
    let mut whole = Show::of(Input::Memory(bytes.clone()), 0.);
    assert_eq!(whole.until(|_| false), Some(Ok(())));
    let seen = &whole.seen;
    assert!(seen.pictures[0].0 == 0. && seen.pictures.len() > 45);
    assert!(seen.heard.len() > 120_000, "{}", seen.heard.len());
    let mut late = Show::of(Input::Memory(bytes.clone()), 2.);
    assert_eq!(late.until(|_| false), Some(Ok(())));
    let seen = &late.seen;
    assert!(seen.pictures[0].0 == 2. && seen.pictures.len() < 40);
    let heard = seen.heard.len();
    assert!((38_000..58_000).contains(&heard), "{heard}");
    // Stopped halfway, it lets the file go.
    let mut stopped = Player::start(Input::Memory(bytes.clone()), 0., None, 1., (0, 0)).unwrap();
    while stopped.picture().is_none() {
        assert!(stopped.poll().is_none());
    }
    drop((whole, late, stopped));
    until("still held", || Arc::strong_count(&bytes) == 1);
    let new: Vec<_> = temporary().difference(&before).cloned().collect();
    let clips = |p: &&PathBuf| p.to_string_lossy().contains("stellarr-clip-");
    assert_eq!(new.iter().filter(clips).count(), 0, "{new:?}");
}

/// The pictures and the sound of a film from memory and over the line are
/// the ones of the same file on the disk.
#[test]
#[ignore = "optional system FFmpeg; synthetic file only"]
fn an_mp4_shows_the_right_second_however_it_is_written_and_comes() {
    let line = Line {
        rate: Some(400_000),
        ..FAST
    };
    for (index_last, wide, delay) in [(false, false, 0), (true, false, 0), (true, true, 1)] {
        let order = Order {
            index_last,
            wide,
            delay,
        };
        let bytes = film(45, order);
        let disk = on_disk(&bytes);
        let memory: Arc<[u8]> = bytes.clone().into();
        let shows = |from: f64| {
            let name = format!("index last {index_last}, wide {wide}, from {from}");
            let mut right = Show::of(disk.clone(), from);
            right.second();
            let served = Served::new(bytes.clone(), line);
            let coming = press(&served);
            for input in [Input::Memory(memory.clone()), Input::Coming(coming.clone())] {
                let mut show = Show::of(input, from);
                show.second();
                assert_eq!(show.seen.pictures[0].0, from, "{name}");
                let off = differ(
                    show.seen.first.as_ref().unwrap(),
                    right.seen.first.as_ref().unwrap(),
                );
                assert!(off < 3., "{name}: {off}");
                // FFmpeg leaves out a wait before all of the film.
                sounds(&name, &show.seen.heard, from as usize);
            }
            assert!(!coming.whole(), "{name}: all of it came first");
            assert!(served.sent() < bytes.len() as u64 / 2, "{name}");
        };
        let shows = &shows;
        thread::scope(|all| {
            for from in [0., 7., 40.] {
                all.spawn(move || shows(from));
            }
        });
    }
}

#[test]
#[ignore = "optional system FFmpeg; synthetic file only"]
fn a_matroska_plays_while_it_comes_and_goes_to_a_second_by_its_cues() {
    let bytes = matroska(40);
    let line = Line {
        rate: Some(400_000),
        ..FAST
    };
    let (disk, memory) = (on_disk(&bytes), Input::Memory(bytes.clone().into()));
    for from in [0., 30.] {
        let mut right = Show::of(disk.clone(), from);
        right.second();
        let served = Served::new(bytes.clone(), line);
        for input in [memory.clone(), Input::Coming(press(&served))] {
            let mut show = Show::of(input, from);
            show.second();
            assert_eq!(show.seen.pictures[0].0, from);
            let off = differ(
                show.seen.first.as_ref().unwrap(),
                right.seen.first.as_ref().unwrap(),
            );
            assert!(off < 3., "from {from}: {off}");
            near("the tone", tone(&show.seen.heard[..48_000], 0, 440.), 0.125);
        }
        // Second 30 lies past the first half.
        let sent = served.sent();
        assert!(sent < bytes.len() as u64 / 2, "from {from}: {sent} bytes");
    }
}

#[test]
#[ignore = "optional system FFmpeg; synthetic file only"]
fn on_a_line_slower_than_the_film_pictures_and_sound_wait_for_each_other() {
    let seconds = 6;
    let bytes = film(seconds, Order::default());
    // It takes about twice as long to come as to play.
    let rate = bytes.len() as u64 / (2 * seconds as u64);
    let line = Line {
        rate: Some(rate),
        ..FAST
    };
    let served = Served::new(bytes, line);
    let started = Instant::now();
    let mut show = Show::of(Input::Coming(press(&served)), 0.);
    assert_eq!(show.until(|_| false), Some(Ok(())));
    let (seen, took) = (&show.seen, started.elapsed().as_secs_f64());
    assert!(took > 1.5 * seconds as f64, "{took}");
    assert!(seen.apart < 0.6, "{} apart", seen.apart);
    let wanted = seconds * 48_000;
    assert!(seen.heard.len().abs_diff(wanted) < 4_800);
    for second in 0..seconds {
        sounds("slow", &seen.heard[second * 48_000..], second);
    }
    assert!(
        seen.pictures.len() > seconds * 20,
        "{}",
        seen.pictures.len()
    );
}

#[test]
#[ignore = "optional system FFmpeg; synthetic file only"]
fn a_film_goes_on_over_a_broken_line_and_says_when_it_is_lost() {
    let bytes = film(8, Order::default());
    let size = bytes.len() as u64;
    let line = Line {
        rate: Some(size / 6),
        ..FAST
    };
    let served = Served::new(bytes.clone(), line);
    served.breaks_after(size / 3);
    let mut show = Show::of(Input::Coming(press(&served)), 0.);
    assert_eq!(show.until(|_| false), Some(Ok(())));
    assert!(show.seen.heard.len().abs_diff(8 * 48_000) < 4_800);
    assert_eq!(served.asked().len(), 2, "{:?}", served.asked());

    let served = Served::new(bytes, line);
    let coming = press(&served);
    let mut show = Show::of(Input::Coming(coming.clone()), 0.);
    show.second();
    served.down(true);
    assert_eq!(show.until(|_| false), Some(Err(crate::NETWORK)));
    assert!(show.player.lost());
    // What came plays on, and the rest is asked for again.
    let at = show.player.position().floor();
    served.down(false);
    let mut again = Show::of(Input::Coming(coming), at);
    again.second();
    sounds("again", &again.seen.heard, at as usize);
}

#[test]
#[ignore = "optional system FFmpeg; synthetic file only"]
fn broken_films_end_as_they_come() {
    let films = [
        film(2, Order::default()),
        film(
            2,
            Order {
                index_last: true,
                ..Order::default()
            },
        ),
        matroska(2),
        av1(2),
    ];
    let play = |bytes: &[u8], seed| {
        let served = Served::new(made::broken(bytes, seed), FAST);
        if let Ok(Source::Video(input)) = served.press("video/mp4") {
            let mut show = Show::of(input, (seed % 2) as f64);
            // It says something or other, but it ends.
            let _ = show.until(|_| false);
        }
    };
    for bytes in &films {
        thread::scope(|all| {
            for seed in 0..12 {
                all.spawn(move || play(bytes, seed));
            }
        });
    }
    let served = Served::new(vec![b'x'; 200_000], FAST);
    let mut nothing = Show::of(Input::Coming(press(&served)), 0.);
    let said = nothing.until(|_| false);
    assert!(
        matches!(said, Some(Err(UNSUPPORTED | UNREADABLE))),
        "{said:?}"
    );
}

#[test]
#[ignore = "optional system FFmpeg; synthetic file only"]
fn av1_plays_in_mp4_and_matroska() {
    let film = Spool::adopt(std::env::temp_dir().join(crate::new_message_id()));
    std::fs::write(film.path(), av1(4)).unwrap();
    // The same pictures in another file.
    let name = format!("av1-{}.mkv", crate::new_message_id());
    let other = Spool::adopt(std::env::temp_dir().join(name));
    let mut cmd = command().unwrap();
    cmd.arg("-i").arg(film.path()).args(["-c", "copy"]);
    assert!(cmd.arg(other.path()).status().unwrap().success());
    let plays = |file: Spool| {
        let file = Input::File(Arc::new(file));
        let mut show = Show::of(file.clone(), 0.);
        assert_eq!(show.until(|_| false), Some(Ok(())));
        let seen = show.seen;
        assert!(seen.pictures.len() > 80, "{}", seen.pictures.len());
        let first = seen.first.unwrap();
        assert_eq!((first.width(), first.height()), (226, 226));
        let light = first.planes()[0].iter();
        let (low, high) = (light.clone().min().unwrap(), light.max().unwrap());
        assert!(high - low > 60, "{low} to {high} is no picture");
        let mut late = Show::of(file, 2.5);
        late.second();
        assert_eq!(late.seen.pictures[0].0, 2.5);
        assert!(differ(late.seen.first.as_ref().unwrap(), &first) < 12.);
    };
    thread::scope(|all| {
        for file in [film, other] {
            all.spawn(move || plays(file));
        }
    });
}

/// A recorder of a screen writes a picture where something changes.
#[test]
#[ignore = "optional system FFmpeg; synthetic file only"]
fn a_film_keeps_the_times_of_its_pictures() {
    // At 0, 0.02, 0.08, 0.18, and so on up to 2 s.
    let own = ["-vf", "setpts=2*N*N", "-fps_mode", "vfr", "-c:v", "libvpx"];
    let args = [&own[..], &["-enc_time_base", "1:1000", "-frames:v", "11"]].concat();
    let film = made_of("testsrc2=s=320x180:r=100", &args);
    let shows = |from: f64| {
        let mut show = Show::of(film.clone(), from);
        assert_eq!(show.until(|_| false), Some(Ok(())), "from {from}");
        seconds(&show.seen)
    };
    let right: Vec<f64> = (0..11).map(|n| f64::from(2 * n * n) / 100.).collect();
    let all = shows(0.);
    // A busy machine may leave one out, and shows none at another time.
    assert!(all.len() > 8, "{all:?}");
    let near = |at: &f64| right.iter().any(|own| (own - at).abs() < 0.002);
    assert!(all.iter().all(near), "{all:?}");
    let first = |from| shows(from)[0];
    assert!((first(1.5) - 1.62).abs() < 0.002);
    // The film stands still there, and past its end.
    for (from, stands) in [(1.3, 1.28), (2., 2.), (2.5, 2.), (9., 2.)] {
        let first = first(from);
        assert!((first - stands).abs() < 0.002, "from {from}: {first}");
    }
}

#[test]
#[ignore = "optional system FFmpeg; synthetic file only"]
fn a_film_shows_up_to_sixty_pictures_a_second_and_is_as_wide_as_it_is_meant() {
    for (rate, shown) in [(60, 60), (120, 60), (25, 25)] {
        let source = format!("testsrc2=s=320x180:r={rate}:d=2");
        let film = made_of(&source, &["-c:v", "libvpx"]);
        // What there is to show, however long it takes to come.
        let mut strip = Strip::start(&programs()[0], film.clone(), Ask::default(), 0).unwrap();
        let (started, mut all) = (Instant::now(), vec![]);
        while !strip.over() {
            assert!(started.elapsed() < Duration::from_secs(30), "no end");
            if strip.fill() {
                all.extend(strip.next.take().map(|shot| shot.at));
            } else {
                thread::sleep(Duration::from_millis(1));
            }
        }
        assert!(all.len().abs_diff(2 * shown) < 2, "{rate}: {}", all.len());
        let least = all.windows(2).map(|w| w[1] - w[0]).fold(1., f64::min);
        assert!(least > 0.014, "{rate}: {least} s apart");
        // Each look shows the picture of its moment. How many looks there are
        // is this machine's matter: a Mac may sleep far longer than asked.
        let mut show = Show::of(film, 0.);
        let (started, mut moments) = (Instant::now(), HashSet::new());
        let ended = loop {
            assert!(started.elapsed() < Duration::from_secs(30), "no end");
            let ended = show.look();
            if ended.is_some() {
                break ended;
            }
            let moment = (show.player.position() + SLACK) * shown as f64;
            moments.insert((moment as usize).min(2 * shown - 1));
            thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(ended, Some(Ok(())));
        let (seen, moments) = (show.seen.pictures.len(), moments.len());
        assert!(10 * seen >= 9 * moments, "{rate}: {seen} at {moments}");
    }
    // Its pixels are twice as wide as tall, and the colours are named.
    let args = [
        "-vf",
        "setsar=2",
        "-c:v",
        "libvpx-vp9",
        "-colorspace",
        "bt709",
    ];
    let args = [&args[..], &["-color_range", "pc"]].concat();
    let film = made_of("testsrc2=s=320x360:r=24:d=1", &args);
    let mut show = Show::of(film, 0.);
    assert_eq!(show.until(|seen| seen.first.is_some()), None);
    let first = show.seen.first.unwrap();
    assert_eq!((first.width(), first.height()), (640, 360));
    let colours = first.colours();
    assert!(colours.matrix == Matrix::Bt709 && colours.full);
}

/// As a browser records somebody who turns the phone.
#[test]
#[ignore = "optional system FFmpeg; synthetic file only"]
fn a_film_that_changes_its_size_goes_on_in_the_new_one() {
    let sizes = [(320, 240), (240, 320), (121, 161)];
    let part = |(w, h): &(u16, u16)| {
        // The test source itself comes in even sizes alone.
        let source = format!("testsrc2=s=320x320:r=24,crop=w={w}:h={h}:x=0:y=0:exact=1");
        encoded(Codec::Vp8, &source, 24)
    };
    let frames = sizes.iter().map(part).collect::<Vec<_>>().concat();
    let pictures = Track {
        pieces: frames
            .chunks(12)
            .map(|p| (p.len() as u32, p.concat()))
            .collect(),
        kind: Kind::Pictures {
            codec: *b"vp08",
            setup: vec![],
            size: sizes[0],
            rate: 24,
            sizes: frames.iter().map(|f| f.len() as u32).collect(),
            whole: vec![1, 25, 49],
        },
    };
    let sound = made::sound(SOUND, &made::scale(SOUND, 3));
    let film = made::mp4(&[pictures, sound], Order::default());
    for input in [on_disk(&film), Input::Memory(film.into())] {
        let mut player = Player::start(input, 0., None, 1., (0, 0)).unwrap();
        let (started, mut seen) = (Instant::now(), vec![]);
        while player.poll().is_none() {
            assert!(started.elapsed() < Duration::from_secs(30), "no end");
            if let Some(shot) = player.picture() {
                seen.push((shot.at, shot.picture.width(), shot.picture.height()));
            }
            thread::sleep(Duration::from_millis(5));
        }
        assert!(seen.len() > 40, "{seen:?}");
        for (at, w, h) in &seen {
            let (right_w, right_h) = sizes[(at + 0.002) as usize];
            assert_eq!((*w, *h), (right_w.into(), right_h.into()), "at {at}");
        }
        assert!(seen.is_sorted_by(|a, b| a.0 < b.0), "{seen:?}");
        let last = seen.last().unwrap().0;
        assert!((last - 71. / 24.).abs() < 0.002, "{last}");
    }
}

/// A film larger than full HD, in a card and over the whole of a window.
#[test]
#[ignore = "optional system FFmpeg; synthetic file only"]
fn a_large_film_goes_by_its_place_on_the_screen_without_a_stop() {
    let film = made_of("testsrc2=s=3840x2160:r=10:d=12", &["-c:v", "libvpx"]);
    let mut player = Player::start(film, 0., None, 1., (400, 225)).unwrap();
    let started = Instant::now();
    let mut last = -1.;
    let mut until = |player: &mut Player, size: (u32, u32)| {
        loop {
            assert!(started.elapsed() < Duration::from_secs(40), "no {size:?}");
            assert_eq!(player.poll(), None, "before {size:?}");
            if let Some(shot) = player.picture() {
                // The first of another size may be the one on the screen.
                assert!(shot.at >= last - SLACK, "{} after {last}", shot.at);
                last = shot.at;
                if (shot.picture.width(), shot.picture.height()) == size {
                    return;
                }
            }
            thread::sleep(player.rest());
        }
    };
    until(&mut player, (2048, 1152));
    player.place((3000, 1700));
    until(&mut player, (3000, 1688));
    // Held, it changes as well.
    player.pause(true);
    let held = player.position();
    player.place((400, 225));
    assert!(player.unsettled());
    until(&mut player, (2048, 1152));
    assert!(player.position() == held && !player.unsettled());
    player.pause(false);
    let after = held + 0.5;
    while player.position() < after {
        assert_eq!(player.poll(), None);
        let _ = player.picture();
        thread::sleep(player.rest());
    }
}

/// An FFmpeg that takes twice as long as the film lasts, unless it is asked
/// for fewer pictures.
#[cfg(unix)]
#[test]
#[ignore = "optional system FFmpeg; synthetic file only"]
fn a_machine_too_slow_for_a_film_gets_half_of_its_pictures() {
    let film = made_of("testsrc2=s=320x180:r=40:d=12", &["-c:v", "libvpx"]);
    let ffmpeg = programs()[0].display().to_string();
    let slow = Spool::adopt(script(&format!(
        "case \"$*\" in *fps=*) exec '{ffmpeg}' \"$@\" ;; esac\n\
         exec '{ffmpeg}' -readrate 0.5 \"$@\""
    )));
    let programs = vec![slow.path().to_owned()];
    let mut player = Player::launch(film, 0., None, 1., (0, 0), programs).unwrap();
    let (started, mut seen) = (Instant::now(), vec![]);
    while player.poll().is_none() {
        assert!(started.elapsed() < Duration::from_secs(40), "no end");
        if let Some(shot) = player.picture() {
            seen.push((shot.at, player.position() - shot.at));
        }
        thread::sleep(Duration::from_millis(5));
    }
    let end: Vec<_> = seen.iter().filter(|(at, _)| *at > 8.).collect();
    assert!((60..=85).contains(&end.len()), "{} in 4 s", end.len());
    // In time again.
    let late = end.iter().map(|(_, late)| *late).fold(0., f64::max);
    assert!(late < LATE, "{late} s late");
}

/// From the press to the first picture and the first sound, for a file
/// fetched whole first, as it was, and for one that plays as it comes.
#[test]
#[ignore = "optional system FFmpeg; synthetic file only"]
fn how_soon_a_file_starts() {
    // 8 Mbit/s and 60 ms to the server and back: all of the longest of these
    // takes 11 s.
    let line = Line {
        parts: true,
        rate: Some(1_000_000),
        wait: Duration::from_millis(60),
    };
    let phone = Order {
        index_last: true,
        ..Order::default()
    };
    let mut figures = String::new();
    // A sound of 48 kHz, half a minute long.
    let sound = made::sound(48_000, &made::scale(48_000, 30));
    let sound = made::mp4(&[sound], phone);
    for from in [0., 25.] {
        let served = Served::new(sound.clone(), line);
        let pressed = Instant::now();
        let Ok(Source::Coming(coming)) = served.press("audio/mp4") else {
            panic!("no sound")
        };
        let mut first = None;
        let ended = player::follow(&coming, from, |pairs| {
            if pairs.is_empty() {
                return Ok(());
            }
            first = Some(pressed.elapsed());
            Err("enough")
        });
        assert_eq!(ended, Err("enough"));
        let first = first.unwrap().as_secs_f64();
        let size = sound.len() as f64 / 1e6;
        writeln!(
            figures,
            "M4A, index last, {size:.1} MB, from {from} s: sound {first:.2} s"
        )
        .unwrap();
        assert!(first < 1., "{figures}");
    }
    let films = [
        ("MP4, index first", film(60, Order::default())),
        ("MP4, index last", film(60, phone)),
        ("Matroska", matroska(60)),
    ];
    for (name, bytes) in films {
        for from in [0., 50.] {
            let served = Served::new(bytes.clone(), line);
            let pressed = Instant::now();
            let mut show = Show::of(Input::Coming(press(&served)), from);
            show.second();
            let picture = (show.seen.pictures[0].1 - pressed).as_secs_f64();
            let sound = (show.seen.sounded.unwrap() - pressed).as_secs_f64();
            let size = bytes.len() as f64 / 1e6;
            writeln!(
                figures,
                "{name}, {size:.1} MB, from {from} s: picture {picture:.2} s, sound {sound:.2} s"
            )
            .unwrap();
            assert!(picture < 3., "{figures}");
        }
    }
    println!("{figures}");
}
