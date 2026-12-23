use super::*;
use std::{
    collections::VecDeque,
    sync::Mutex,
    time::{Duration, Instant},
};

/// 20 ms at 48 kHz, what a speaker takes at a time.
const FRAME: usize = 960;

type Queue = Arc<Mutex<VecDeque<[f32; 2]>>>;

fn held() -> (Queue, Option<Route>) {
    let queue: Queue = Arc::default();
    (queue.clone(), Some(Route::Held(queue)))
}

/// A mono WAV at 48 kHz: a steady tone for `loud` seconds, then silence
/// for `quiet` seconds.
fn wave(loud: f64, quiet: f64) -> Arc<[u8]> {
    let loud = (loud * 48_000.) as usize;
    let quiet = (quiet * 48_000.) as usize;
    let data = ((loud + quiet) * 2) as u32;
    let mut out = Vec::with_capacity(44 + data as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&48_000u32.to_le_bytes());
    out.extend_from_slice(&96_000u32.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data.to_le_bytes());
    for i in 0..loud {
        let x = if (i / 24) % 2 == 0 { 8000i16 } else { -8000 };
        out.extend_from_slice(&x.to_le_bytes());
    }
    out.resize(44 + data as usize, 0);
    out.into()
}

/// Takes from the held queue as a speaker would and follows the clip until
/// `done` says so.
fn run_until(
    clip: &mut Clip,
    queue: &Queue,
    route: &Option<Route>,
    mut done: impl FnMut(&Clip) -> bool,
) -> usize {
    let started = Instant::now();
    let mut taken = 0;
    while !done(clip) {
        assert!(started.elapsed() < Duration::from_secs(10), "timed out");
        {
            let mut q = queue.lock().unwrap();
            let n = FRAME.min(q.len());
            q.drain(..n);
            taken += n;
        }
        clip.tick(route.clone());
        std::thread::sleep(Duration::from_millis(1));
    }
    taken
}

fn wait_for_samples(queue: &Queue) {
    let started = Instant::now();
    while queue.lock().unwrap().is_empty() {
        assert!(started.elapsed() < Duration::from_secs(5), "no sound came");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn nothing_is_fetched_until_play_and_the_file_then_plays_to_its_end() {
    let (queue, route) = held();
    let mut clip = Clip::new(Kind::Sound, Some(0.5));
    assert!(!clip.busy(), "an untouched clip asks for nothing");
    assert!(clip.toggle(route.clone()), "the first press fetches");
    assert!(clip.state.loading && !clip.state.playing);
    assert!(!clip.toggle(route.clone()), "one fetch at a time");
    clip.arrived(Ok(Source::Sound(wave(0.25, 0.25))), route.clone());
    assert!(clip.state.playing && !clip.state.loading);
    let taken = run_until(&mut clip, &queue, &route, |c| !c.state.playing);
    assert_eq!(taken, 24_000, "the whole file went out");
    assert_eq!(clip.state.position, 0., "the end rewinds");
    assert!(!clip.state.failed);
    run_until(&mut clip, &queue, &route, |c| c.peaks.is_some());
    let peaks = clip.peaks.as_ref().unwrap();
    assert_eq!(peaks.len(), peaks::BAR_COUNT);
    assert!(peaks[0] > 0.999, "the loud half is the loudest");
    assert_eq!(peaks[peaks::BAR_COUNT - 1], 0., "the quiet half is silent");
    assert_eq!(clip.state.duration, 0.5, "the measured length");
    assert!(!clip.toggle(route.clone()), "a fetched file plays at once");
    assert!(clip.state.playing);
    assert_eq!(
        run_until(&mut clip, &queue, &route, |c| !c.state.playing),
        24_000,
        "played again from the start"
    );
}

#[test]
fn a_vorbis_webm_plays_left_and_right_and_shows_its_length() {
    let (queue, route) = held();
    let mut clip = Clip::new(Kind::Sound, None);
    clip.toggle(route.clone());
    let file = &include_bytes!("../voice/audio/sound/stereo-vorbis.webm")[..];
    clip.arrived(Ok(Source::Sound(file.into())), route.clone());
    let started = Instant::now();
    let mut heard = Vec::new();
    while clip.state.playing || clip.peaks.is_none() {
        assert!(started.elapsed() < Duration::from_secs(10), "timed out");
        heard.extend(queue.lock().unwrap().drain(..));
        clip.tick(route.clone());
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(!clip.state.failed);
    assert!((clip.state.duration - 0.4).abs() < 0.01);
    assert!((heard.len() as f64 / 48_000. - 0.4).abs() < 0.01);
    // 440 Hz at 0.5 on the left, 1000 Hz at 0.25 on the right.
    let peak = |side: usize| heard.iter().fold(0f32, |m, pair| m.max(pair[side].abs()));
    assert!((peak(0) - 0.5).abs() < 0.05, "left {}", peak(0));
    assert!((peak(1) - 0.25).abs() < 0.05, "right {}", peak(1));
}

#[test]
fn two_clips_play_at_once_as_on_the_web() {
    let (first_queue, first_route) = held();
    let (second_queue, second_route) = held();
    let mut first = Clip::new(Kind::Sound, None);
    let mut second = Clip::new(Kind::Sound, None);
    first.toggle(first_route.clone());
    first.arrived(Ok(Source::Sound(wave(2., 0.))), first_route.clone());
    second.toggle(second_route.clone());
    second.arrived(Ok(Source::Sound(wave(2., 0.))), second_route.clone());
    wait_for_samples(&first_queue);
    wait_for_samples(&second_queue);
    first.tick(first_route.clone());
    second.tick(second_route.clone());
    assert!(
        first.state.playing && second.state.playing,
        "starting one leaves the other playing"
    );
    first.stop();
    assert!(!first.state.playing && second.state.playing);
}

#[test]
fn pausing_holds_the_place_and_play_resumes_from_it() {
    let (queue, route) = held();
    let mut clip = Clip::new(Kind::Sound, Some(1.));
    clip.toggle(route.clone());
    clip.arrived(Ok(Source::Sound(wave(1., 0.))), route.clone());
    run_until(&mut clip, &queue, &route, |c| c.state.position >= 0.2);
    assert!(!clip.toggle(route.clone()));
    assert!(!clip.state.playing);
    let held_at = clip.state.position;
    queue.lock().unwrap().clear();
    std::thread::sleep(Duration::from_millis(40));
    clip.tick(route.clone());
    assert!(
        (clip.state.position - held_at).abs() < 0.03,
        "the place holds while paused"
    );
    assert!(!clip.toggle(route.clone()));
    assert!(clip.state.playing);
    run_until(&mut clip, &queue, &route, |c| {
        c.state.position > held_at + 0.1
    });
    assert!(clip.state.playing);
}

#[test]
fn seeking_while_paused_moves_without_playing_and_play_starts_there() {
    let (queue, route) = held();
    let mut clip = Clip::new(Kind::Sound, Some(1.));
    clip.toggle(route.clone());
    clip.arrived(Ok(Source::Sound(wave(1., 0.))), route.clone());
    wait_for_samples(&queue);
    clip.toggle(route.clone());
    queue.lock().unwrap().clear();
    clip.seek(0.75, route.clone());
    assert_eq!(clip.state.position, 0.75);
    assert!(!clip.state.playing);
    std::thread::sleep(Duration::from_millis(30));
    assert!(
        queue.lock().unwrap().is_empty(),
        "a paused seek sends nothing"
    );
    clip.toggle(route.clone());
    let taken = run_until(&mut clip, &queue, &route, |c| !c.state.playing);
    assert_eq!(taken, 12_000, "the last quarter second");
}

#[test]
fn seeking_while_playing_carries_on_from_the_new_point() {
    let (queue, route) = held();
    let mut clip = Clip::new(Kind::Sound, Some(1.));
    clip.toggle(route.clone());
    clip.arrived(Ok(Source::Sound(wave(1., 0.))), route.clone());
    wait_for_samples(&queue);
    queue.lock().unwrap().clear();
    clip.seek(0.5, route.clone());
    assert!(clip.state.playing);
    let taken = run_until(&mut clip, &queue, &route, |c| !c.state.playing);
    assert!(
        (24_000..=24_000 + 5 * FRAME).contains(&taken),
        "half a second from the new point, give or take what was queued: {taken}"
    );
}

#[test]
fn an_unreadable_file_turns_play_off_and_a_lost_fetch_leaves_it_on() {
    let (queue, route) = held();
    let mut clip = Clip::new(Kind::Sound, None);
    clip.toggle(route.clone());
    clip.arrived(
        Ok(Source::Sound(Arc::from(&b"not a sound"[..]))),
        route.clone(),
    );
    run_until(&mut clip, &queue, &route, |c| c.state.failed);
    assert!(!clip.state.playing);
    assert!(!clip.toggle(route.clone()), "play stays off");
    assert!(!clip.state.loading);

    let mut clip = Clip::new(Kind::Sound, None);
    clip.toggle(route.clone());
    clip.arrived(Err(fetch::UNPLAYABLE), route.clone());
    assert!(clip.state.failed, "a file this client will not play");

    let mut clip = Clip::new(Kind::Sound, None);
    clip.toggle(route.clone());
    clip.arrived(Err(crate::NETWORK), route.clone());
    assert!(clip.state.fetch_failed && !clip.state.failed);
    assert!(clip.toggle(route.clone()), "another press fetches again");
}

#[test]
fn a_late_answer_after_leaving_is_ignored() {
    let (_, route) = held();
    let mut clip = Clip::new(Kind::Sound, None);
    clip.arrived(Ok(Source::Sound(wave(0.1, 0.))), route.clone());
    assert!(!clip.state.playing, "no press, no play");
}

#[test]
fn a_new_route_takes_the_sound_from_where_it_is() {
    let (first_queue, first_route) = held();
    let (second_queue, second_route) = held();
    let mut clip = Clip::new(Kind::Sound, Some(1.));
    clip.toggle(first_route.clone());
    clip.arrived(Ok(Source::Sound(wave(1., 0.))), first_route.clone());
    run_until(&mut clip, &first_queue, &first_route, |c| {
        c.state.position >= 0.3
    });
    let at = clip.state.position;
    clip.tick(second_route.clone());
    let taken = run_until(&mut clip, &second_queue, &second_route, |c| {
        !c.state.playing
    });
    let expected = ((1. - at) * 48_000.) as usize;
    assert!(
        taken.abs_diff(expected) <= FRAME,
        "the rest went the new way: {taken} against {expected}"
    );
}

#[test]
fn kinds_follow_the_content_type() {
    assert_eq!(Kind::of("video/mp4"), Some(Kind::Video));
    assert_eq!(Kind::of("audio/ogg; codecs=opus"), Some(Kind::Sound));
    assert_eq!(Kind::of("image/png"), None);
}

#[test]
#[ignore = "needs FFmpeg"]
fn a_video_shows_its_first_picture_plays_and_ends() {
    let dir = std::env::temp_dir().join(format!("stellarr-media-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = clip::synthetic(&dir, 1).unwrap();
    let file = Arc::new(Spool::adopt(path));
    let (queue, route) = held();
    let mut clip = Clip::new(Kind::Video, None);
    clip.toggle(route.clone());
    clip.arrived(Ok(Source::Video(Input::File(file))), route.clone());
    run_until(&mut clip, &queue, &route, |c| c.picture.is_some());
    let picture = clip.picture.as_ref().unwrap();
    assert_eq!((picture.width(), picture.height()), (320, 180));
    run_until(&mut clip, &queue, &route, |c| !c.state.playing);
    assert!(!clip.state.failed);
    assert!((clip.state.duration - 1.).abs() < 0.1);
    let _ = std::fs::remove_dir_all(dir);
}

/// A stand-in for the server's file route. It answers every request with
/// `body`, saying it is `length` bytes long, and keeps the request lines.
pub(crate) fn stand_in(
    body: Vec<u8>,
    length: usize,
) -> (crate::http::Api, Arc<Mutex<Vec<String>>>) {
    use std::io::{BufRead, BufReader, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let seen: Arc<Mutex<Vec<String>>> = Arc::default();
    let log = seen.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { return };
            let mut reader = BufReader::new(stream);
            let mut head = String::new();
            while !head.ends_with("\r\n\r\n") {
                if reader.read_line(&mut head).unwrap_or(0) == 0 {
                    break;
                }
            }
            log.lock().unwrap().push(head.clone());
            let mut out = reader.into_inner();
            let _ = write!(
                out,
                "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n"
            );
            let _ = out.write_all(&body);
        }
    });
    let api = crate::http::Api {
        origin,
        cookie: "session=stand-in".parse().unwrap(),
        server: "srv".into(),
        client: reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .build()
            .unwrap(),
    };
    (api, seen)
}

fn upload(id: &str, content_type: &str, size: usize) -> crate::chat_ops::Attachment {
    crate::chat_ops::Attachment {
        id: id.into(),
        name: "clip".into(),
        size: size as u64,
        content_type: content_type.into(),
        ..Default::default()
    }
}

#[tokio::test]
async fn a_press_of_play_fetches_the_file_once_from_its_own_path() {
    let sound = wave(0.1, 0.);
    let (api, seen) = stand_in(sound.to_vec(), sound.len());
    let file = upload("0f0e-11", "audio/wav", sound.len());
    let (tx, mut rx) = tokio::sync::mpsc::channel(4);
    let started = fetch::spawn(api, "room".into(), file, tx);
    assert!(
        matches!(&started, crate::chat_ops::ResultView::Media(Fetched { attachment, result: None }) if attachment == "0f0e-11"),
        "the answer comes at once and says the file is on its way"
    );
    let Some(crate::Event::Chat(channel, crate::chat_ops::ResultView::Media(fetched))) =
        rx.recv().await
    else {
        panic!("no file came")
    };
    assert_eq!(channel, "room");
    assert_eq!(fetched.attachment, "0f0e-11");
    let Some(Ok(source)) = fetched.result else {
        panic!("{:?}", fetched.result)
    };
    assert_eq!(all(source).await, sound[..]);
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 1, "one request for one press");
    assert!(seen[0].starts_with("GET /assets/0f0e-11 HTTP/1.1\r\n"));
    assert!(seen[0].to_lowercase().contains("cookie: session=stand-in"));
}

/// The whole file, once it is here.
async fn all(source: Source) -> Vec<u8> {
    let bytes = tokio::task::spawn_blocking(move || source.bytes().unwrap());
    bytes.await.unwrap()
}

#[tokio::test]
async fn files_it_will_not_play_are_never_requested() {
    let (api, seen) = stand_in(vec![0; 16], 16);
    for file in [
        upload("0f0e-12", "audio/ogg", fetch::MAX as usize + 1),
        upload("0f0e-13", "video/mp4", fetch::MAX as usize + 1),
        upload("0f0e-14", "application/pdf", 16),
        upload("0f0e-15", "audio/ogg", 0),
        upload("../x", "audio/ogg", 16),
    ] {
        assert_eq!(
            fetch::fetch(&api, &file).await.err(),
            Some(fetch::UNPLAYABLE)
        );
    }
    assert!(seen.lock().unwrap().is_empty());
}

/// A server may take larger files than it does by default.
#[tokio::test]
async fn long_sound_is_kept_on_the_disk() {
    for (size, disk) in [(4096, false), (25 * 1024 * 1024 + 1, true)] {
        let (api, _) = stand_in(vec![7; size], size);
        let file = upload("0f0e-18", "audio/ogg", size);
        let source = fetch::fetch(&api, &file).await.unwrap();
        let Source::Coming(coming) = source.clone() else {
            panic!("{source:?}")
        };
        assert_eq!(all(source).await.len(), size);
        assert_eq!(coming.spool().is_some(), disk, "{size} bytes");
    }
}

#[tokio::test]
async fn a_short_or_long_answer_is_refused() {
    let (api, _) = stand_in(vec![1; 10], 10);
    let file = upload("0f0e-16", "audio/wav", 20);
    assert!(
        fetch::fetch(&api, &file).await.is_err(),
        "fewer bytes than stored"
    );
    let file = upload("0f0e-17", "audio/wav", 5);
    assert!(
        fetch::fetch(&api, &file).await.is_err(),
        "more bytes than stored"
    );
}

#[tokio::test]
async fn a_video_lands_in_a_private_file_that_goes_with_its_last_player() {
    let body: Vec<u8> = (0..4096u32).map(|i| i as u8).collect();
    let (api, _) = stand_in(body.clone(), body.len());
    let file = upload("0f0e-18", "video/mp4", body.len());
    let source = fetch::fetch(&api, &file).await.unwrap();
    assert_eq!(all(source.clone()).await, body);
    let Source::Video(Input::Coming(film)) = source else {
        panic!("no video")
    };
    let spool = film.spool().unwrap();
    drop(film);
    let path = spool.path().to_path_buf();
    assert_eq!(std::fs::read(&path).unwrap(), body);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600, "readable by this user alone");
    }
    drop(spool);
    assert!(!path.exists());
}

/// A line on which three seconds of sound take five.
const SLOW: serve::Line = serve::Line {
    rate: Some(60_000),
    ..serve::FAST
};

#[test]
fn a_sound_plays_before_all_of_it_came_and_shows_its_bars_then() {
    let sound = wave(1.5, 1.5);
    let served = serve::Served::new(sound.to_vec(), SLOW);
    let (queue, route) = held();
    let mut clip = Clip::new(Kind::Sound, Some(3.));
    assert!(clip.toggle(route.clone()));
    clip.arrived(served.press("audio/wav"), route.clone());
    assert!(clip.state.playing && !clip.state.loading);
    run_until(&mut clip, &queue, &route, |c| c.state.position > 0.2);
    assert!(served.sent() < sound.len() as u64 / 2, "{}", served.sent());
    assert!(clip.peaks.is_none());
    // The line is slower than the sound: it waits, and goes on to its end.
    run_until(&mut clip, &queue, &route, |c| !c.state.playing);
    assert!(!clip.state.failed && !clip.state.fetch_failed);
    run_until(&mut clip, &queue, &route, |c| c.peaks.is_some());
    assert!(clip.peaks.as_ref().unwrap()[0] > 0.999);
}

#[test]
fn a_connection_lost_while_it_plays_leaves_the_place_and_another_press_goes_on() {
    let sound = wave(3., 0.);
    let served = serve::Served::new(sound.to_vec(), SLOW);
    let (queue, route) = held();
    let mut clip = Clip::new(Kind::Sound, Some(3.));
    clip.toggle(route.clone());
    clip.arrived(served.press("audio/wav"), route.clone());
    run_until(&mut clip, &queue, &route, |c| c.state.position > 0.2);
    served.down(true);
    run_until(&mut clip, &queue, &route, |c| c.state.fetch_failed);
    assert!(!clip.state.playing && !clip.state.failed);
    let at = clip.state.position;
    assert!(at > 0.2 && at < 3.);
    served.down(false);
    assert!(
        !clip.toggle(route.clone()),
        "what is here is not fetched again"
    );
    assert!(clip.state.playing && !clip.state.fetch_failed);
    let taken = run_until(&mut clip, &queue, &route, |c| !c.state.playing);
    let rest = ((3. - at) * 48_000.) as usize;
    assert!(taken.abs_diff(rest) <= FRAME, "{taken} against {rest}");
    assert_eq!(served.asked().iter().filter(|from| **from == 0).count(), 1);
}

#[test]
fn a_seek_past_what_came_plays_from_there_at_once() {
    let sound = wave(20., 0.);
    let served = serve::Served::new(
        sound.to_vec(),
        serve::Line {
            rate: Some(200_000),
            ..SLOW
        },
    );
    let (queue, route) = held();
    let mut clip = Clip::new(Kind::Sound, Some(20.));
    clip.toggle(route.clone());
    clip.arrived(served.press("audio/wav"), route.clone());
    run_until(&mut clip, &queue, &route, |c| c.state.position > 0.1);
    let started = Instant::now();
    clip.seek(18., route.clone());
    run_until(&mut clip, &queue, &route, |c| c.state.position > 18.1);
    assert!(started.elapsed() < Duration::from_secs(3));
    assert!(served.asked().len() >= 2, "{:?}", served.asked());
}
