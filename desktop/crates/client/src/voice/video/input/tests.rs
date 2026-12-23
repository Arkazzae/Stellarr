use super::super::{
    clip::{Player, synthetic},
    command,
};
use super::*;
use crate::voice::audio::player::Route;
use std::{
    collections::HashSet,
    path::PathBuf,
    sync::Mutex,
    time::{Duration, Instant},
};

#[test]
fn a_file_in_memory_is_named_by_the_pipe_alone() {
    let words = |input: &Input, from| {
        let mut cmd = Command::new("ffmpeg");
        input.open(from).unwrap().name(&mut cmd);
        let words = cmd.get_args().map(|a| a.to_str().unwrap().to_owned());
        words.collect::<Vec<_>>().join(" ")
    };
    let film = Input::Memory(Arc::from(&b"\x1a\x45\xdf\xa3"[..]));
    let name = "-protocol_whitelist pipe -i pipe:0";
    assert_eq!(words(&film, None), name);
    assert_eq!(words(&film, Some(0.)), name);
    assert_eq!(words(&film, Some(90.)), format!("{name} -ss 90.000"));
    let phone = Input::Memory(Arc::from(&b"\0\0\0\x0cftypisom"[..]));
    assert_eq!(words(&phone, Some(5.)), format!("{name} -ss 5.000"));
    assert_eq!(words(&phone, Some(90.)), format!("-ss 90.000 {name}"));
}

/// What this process keeps in the temporary folder.
fn temporary() -> HashSet<PathBuf> {
    let files = std::fs::read_dir(std::env::temp_dir()).unwrap();
    files.filter_map(|f| Some(f.ok()?.path())).collect()
}
/// Plays the input from `from` seconds to its end: when its first picture
/// was, how many there were and how much sound.
fn played(input: Input, from: f64) -> (f64, usize, usize) {
    let queue: Arc<Mutex<std::collections::VecDeque<_>>> = Arc::default();
    let route = Some(Route::Held(queue.clone()));
    let mut player = Player::start(input, from, route, 1.).unwrap();
    let started = Instant::now();
    let (mut first, mut pictures, mut heard) = (None, 0, 0);
    loop {
        assert!(started.elapsed() < Duration::from_secs(60), "no end");
        if let Some(p) = player.picture() {
            first.get_or_insert(p.at);
            pictures += 1;
        }
        heard += queue.lock().unwrap().drain(..).count();
        if let Some(result) = player.poll() {
            assert_eq!(result, Ok(()));
            return (first.unwrap(), pictures, heard);
        }
        thread::sleep(Duration::from_millis(5));
    }
}

/// Needs FFmpeg, which the test machine lacks; CI has it.
#[test]
#[ignore = "optional system FFmpeg; synthetic file only"]
fn a_video_in_memory_plays_seeks_and_leaves_no_file() {
    let made = Spool::adopt(synthetic(&std::env::temp_dir(), 3).unwrap());
    let bytes: Arc<[u8]> = std::fs::read(made.path()).unwrap().into();
    drop(made);
    let before = temporary();
    let whole = played(Input::Memory(bytes.clone()), 0.);
    assert!(
        whole.0 == 0. && whole.1 > 45 && whole.2 > 120_000,
        "{whole:?}"
    );
    let late = played(Input::Memory(bytes.clone()), 2.);
    assert!(late.0 == 2. && late.1 < 40, "{late:?}");
    assert!((38_000..58_000).contains(&late.2), "{late:?}");
    // Stopped halfway, it lets the file go.
    let mut stopped = Player::start(Input::Memory(bytes.clone()), 0., None, 1.).unwrap();
    while stopped.picture().is_none() {
        assert!(stopped.poll().is_none());
    }
    drop(stopped);
    let started = Instant::now();
    while Arc::strong_count(&bytes) > 1 {
        assert!(started.elapsed() < Duration::from_secs(10), "still held");
        thread::sleep(Duration::from_millis(5));
    }
    let new: Vec<_> = temporary().difference(&before).cloned().collect();
    let clips = |p: &&PathBuf| p.to_string_lossy().contains("stellarr-clip-");
    assert_eq!(new.iter().filter(clips).count(), 0, "{new:?}");
}

/// A phone's MP4 has its index last. Needs an FFmpeg that writes MP4, which
/// the one shipped with the app does not.
#[test]
#[ignore = "optional system FFmpeg; synthetic file only"]
fn an_mp4_with_its_index_last_plays_from_memory() {
    let path = std::env::temp_dir().join(format!("phone-{}.mp4", crate::new_message_id()));
    let mut cmd = command().unwrap();
    cmd.args(["-f", "lavfi", "-i", "testsrc2=s=320x180:r=24:d=40"])
        .args(["-f", "lavfi", "-i", "sine=frequency=440:duration=40"])
        .args(["-shortest", "-c:v", "mpeg4", "-c:a", "aac"])
        .arg(&path);
    let written = cmd.status().is_ok_and(|s| s.success());
    let file = Spool::adopt(path);
    if !written {
        return;
    }
    let bytes: Arc<[u8]> = std::fs::read(file.path()).unwrap().into();
    for from in [10., 37.] {
        let late = played(Input::Memory(bytes.clone()), from);
        assert_eq!(late.0, from);
        let sound = (40. - from) * 48_000.;
        assert!((late.2 as f64 - sound).abs() < 9_000., "{late:?}");
    }
}
