use super::*;
use std::{
    collections::VecDeque,
    sync::Mutex,
    time::{Duration, Instant},
};
use stellarr_client::{
    awake::Need,
    images::Wants,
    media::{Fetched, MAX_WAVE, Picture, Source, Wave},
};

type Queue = Arc<Mutex<VecDeque<[f32; 2]>>>;

pub(in crate::chat_ops) fn scene(w: u32, h: u32) -> ChatScene {
    ChatScene::connected(w, h, "Klub".into(), "Ja".into(), vec!["ogólny".into()])
}

/// Sound goes to a queue the test drains, as a speaker would.
pub(crate) fn held(c: &mut ChatScene) -> Queue {
    let queue: Queue = Arc::default();
    c.clips.route = Some(Route::Held(queue.clone()));
    queue
}

pub(crate) fn upload(id: &str, content_type: &str, voice: bool) -> Attachment {
    Attachment {
        id: id.into(),
        name: format!("{id}.bin"),
        size: 48_000,
        content_type: content_type.into(),
        is_voice_message: voice,
        ..Default::default()
    }
}

fn video(id: &str, w: i64, h: i64, seconds: f64) -> Attachment {
    Attachment {
        name: "wycieczka.mp4".into(),
        width: Some(w),
        height: Some(h),
        duration_seconds: Some(stellarr_client::chat_ops::Seconds(seconds)),
        poster_url: Some(format!("/assets/{id}/poster")),
        ..upload(id, "video/mp4", false)
    }
}

/// Puts one message per attachment list in the room, in order.
pub(crate) fn post(c: &mut ChatScene, files: Vec<Vec<Attachment>>) {
    let messages = files.into_iter().enumerate().map(|(i, attachments)| Wire {
        id: format!("m{i}"),
        content: if i % 2 == 0 {
            "Zobaczcie".into()
        } else {
            String::new()
        },
        attachments,
        ..Default::default()
    });
    post_as(c, messages.collect())
}
/// Puts Ada's `messages` in the room.
fn post_as(c: &mut ChatScene, messages: Vec<Wire>) {
    let raws: Vec<Arc<Wire>> = messages
        .into_iter()
        .map(|mut m| {
            m.author.display_name = "Ada".into();
            Arc::new(m)
        })
        .collect();
    let rows: Vec<crate::Message> = raws
        .iter()
        .map(|raw| crate::Message {
            raw: Some(raw),
            id: &raw.id,
            name: &raw.author.display_name,
            author_id: "u1",
            created_at: "2026-12-21T10:00:00Z",
            content: &raw.content,
            edited: false,
            own: false,
            reply: None,
            likes: 0,
            liked: false,
        })
        .collect();
    c.snapshot(0, rows, false);
}

/// How the player of file `id` stands, if it has one.
pub(crate) fn player<'a>(c: &'a ChatScene, id: &str) -> Option<&'a media::Playback> {
    Some(&c.clips.players.get(id)?.clip.state)
}

/// A mono WAV at 48 kHz: a tone for `seconds`.
pub(crate) fn wave(seconds: f64) -> Arc<[u8]> {
    let n = (seconds * 48_000.) as usize;
    let data = (n * 2) as u32;
    let mut out = Vec::new();
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    for v in [1u16, 1] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(&48_000u32.to_le_bytes());
    out.extend_from_slice(&96_000u32.to_le_bytes());
    for v in [2u16, 16] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data.to_le_bytes());
    for i in 0..n {
        let x: i16 = if (i / 24) % 2 == 0 { 6000 } else { -6000 };
        out.extend_from_slice(&x.to_le_bytes());
    }
    out.into()
}

fn part(c: &ChatScene, i: usize, n: usize, part: Part) -> Rect {
    c.clip_controls(i)
        .into_iter()
        .find(|(k, _)| *k == Control::Clip(i, n, part))
        .map(|(_, r)| r)
        .unwrap_or_else(|| panic!("no {part:?} in row {i}"))
}

pub(in crate::chat_ops) fn click(c: &mut ChatScene, r: Rect) {
    let (x, y) = (r.x + r.width as i32 / 2, r.y + r.height as i32 / 2);
    c.event(Event::Move(x, y), 0);
    c.event(Event::Down, 0);
    c.event(Event::Up, 0);
}

/// Clicks the middle of a part of row `i`'s `n`th player.
fn press(c: &mut ChatScene, i: usize, n: usize, which: Part) {
    let r = part(c, i, n, which);
    click(c, r);
}

fn arrive(c: &mut ChatScene, id: &str, result: Result<Source, &'static str>) {
    c.chat_result(
        0,
        ResultView::Media(Fetched {
            attachment: id.into(),
            result: None,
        }),
    );
    c.chat_result(
        0,
        ResultView::Media(Fetched {
            attachment: id.into(),
            result: Some(result),
        }),
    );
}

/// Drains the queue as a speaker would and follows the players until
/// `done`.
fn run(c: &mut ChatScene, queue: &Queue, mut done: impl FnMut(&ChatScene) -> bool) {
    let started = Instant::now();
    let mut now = 0;
    while !done(c) {
        assert!(started.elapsed() < Duration::from_secs(10), "timed out");
        {
            let mut q = queue.lock().unwrap();
            let n = q.len().min(960);
            q.drain(..n);
        }
        now += 20;
        c.tick(now);
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn state<'a>(c: &'a ChatScene, id: &str) -> &'a media::Playback {
    &c.clips.players[id].clip.state
}

#[test]
fn cards_follow_the_web_geometry_in_every_window() {
    use crate::controls::Screen;
    let window = |w, h, touch| {
        let screen = Screen::of(w, h);
        Type::default().within(Screen { touch, ..screen })
    };
    let desk = window(1280, 800, false);
    // 16:9 fills the web's 420 px; a column narrower than that is filled.
    // The stage keeps the ratio inside the card's 1 px border.
    let wide = video("v", 1920, 1080, 12.);
    assert_eq!(card_size(&wide, 700, desk), Some((420, 237.125)));
    assert_eq!(card_size(&wide, 260, desk), Some((260, 147.125)));
    // A tall video's card is 400 px times its ratio wide, as the web's, and
    // 62% of a low window.
    let tall = video("t", 1080, 1920, 12.);
    let (w, h) = card_size(&tall, 700, desk).unwrap();
    assert_eq!(w, 225);
    assert!((398. ..=399.).contains(&h), "{h}");
    let (_, h) = card_size(&tall, 700, window(1280, 500, false)).unwrap();
    assert!((308. ..=310.).contains(&h), "{h}");
    // Without a measured size, the web's 16:9.
    let plain = upload("p", "video/webm", false);
    assert_eq!(card_size(&plain, 700, desk), Some((420, 237.125)));
    // Sound, as the web's cards measure: a note and a file on a wide window,
    // under a finger, and in a small one with the time under the waveform.
    let (note, file) = (
        upload("a", "audio/ogg", true),
        upload("b", "audio/mpeg", false),
    );
    let tall = |style| [&note, &file].map(|f| card_size(f, 300, style).unwrap().1);
    assert_eq!(tall(desk), [82.1875, 89.]);
    assert_eq!(tall(window(1280, 800, true)), [94.1875, 119.]);
    assert_eq!(tall(window(500, 800, false)), [95.375, 120.1875]);
    // A file over the limit, or of no length, stays a file card.
    let huge = Attachment {
        size: media::fetch::MAX + 1,
        ..wide.clone()
    };
    assert_eq!(card_size(&huge, 700, desk), None);
    assert_eq!(plays(&huge), None);
    let page = upload("x", "application/pdf", false);
    assert_eq!(card_size(&page, 700, desk), None);
}

#[test]
fn a_small_window_puts_the_time_under_the_waveform() {
    for (w, under) in [(521, false), (520, true)] {
        let style = Type::default().within(crate::controls::Screen::of(w, 800));
        let file = upload("b", "audio/mpeg", false);
        let tall = card_size(&file, 400, style).unwrap().1.round() as u32;
        let card = Rect::new(0, 0, 400, tall);
        let at = sound_parts(&file, card, "0:00 / 3:04", style);
        let wave = at.parts[1].1;
        assert_eq!(at.time.y >= wave.y + wave.height as i32, under, "{w}");
        assert_eq!(at.time.x == wave.x, under, "{w}");
    }
}

#[test]
fn the_band_between_the_controls_does_not_play_the_video() {
    let mut c = scene(1280, 800);
    held(&mut c);
    post(&mut c, vec![vec![video("v", 1280, 720, 9.)]]);
    let play = part(&c, 0, 0, Part::Play);
    let seek = part(&c, 0, 0, Part::Seek);
    let mut at = |x, y| {
        c.event(Event::Move(x, y), 0);
        c.event(Event::Down, 0);
        c.event(Event::Up, 0);
        c.take_action().is_some()
    };
    assert!(!at(play.x + play.width as i32 + 70, play.y + 15));
    assert!(at(seek.x + 60, seek.y - 40));
}

#[test]
fn play_grows_under_the_pointer_and_the_window_then_rests() {
    let mut c = scene(1280, 800);
    c.steady_caret();
    post(&mut c, vec![vec![upload("a", "audio/ogg", true)]]);
    let mut s = Surface::recorder(1280, 800);
    let mut draw = |c: &ChatScene, now| {
        s.reset();
        s.frame(now, stellarr_ui::motion::Reduce::Off);
        c.draw(&mut s);
        // Only what the pointer scales is drawn as a group.
        (s.layers().len(), s.next_frame().is_some())
    };
    for now in [0, 1000] {
        draw(&c, now);
    }
    let resting = draw(&c, 2000);
    let r = part(&c, 0, 0, Part::Play);
    c.event(Event::Move(r.x + 16, r.y + 16), 2000);
    draw(&c, 2000);
    let growing = draw(&c, 2045);
    assert!(growing.0 > resting.0 && growing.1);
    let grown = draw(&c, 3000);
    assert!(grown.0 > resting.0 && !grown.1);
    c.event(Event::Leave, 3000);
    draw(&c, 3000);
    assert_eq!(draw(&c, 4000), resting);
}

#[test]
fn rows_make_room_for_their_players_at_1280_and_narrow() {
    for (w, h) in [(1280, 800), (420, 720)] {
        let mut c = scene(w, h);
        post(
            &mut c,
            vec![
                vec![video("v", 1280, 720, 9.)],
                vec![upload("a", "audio/ogg", true)],
                vec![upload("b", "audio/mpeg", false)],
            ],
        );
        let column = c.geometry.column();
        for (i, (kind, voice)) in [
            (Kind::Video, false),
            (Kind::Sound, true),
            (Kind::Sound, false),
        ]
        .into_iter()
        .enumerate()
        {
            let row = &c.room().messages[i];
            let f = &row.wire().unwrap().attachments[0];
            assert_eq!(plays(f), Some(kind));
            assert_eq!(f.is_voice_message, voice);
            let (cw, ch) = card_size(f, column, c.appearance.style).unwrap();
            let ch = ch.round() as u32;
            assert!(cw <= column.min(420), "{w}: {cw} in {column}");
            assert_eq!(row.extra_height(column, c.appearance.style), 6 + ch);
            // Every part lies on the card, inside the column.
            let cards = c.clip_cards(&c.front(), i);
            let [(0, card)] = cards[..] else {
                panic!("{cards:?}")
            };
            assert_eq!((card.width, card.height), (cw, ch));
            for (_, r) in c.clip_controls(i) {
                assert!(
                    r.x >= card.x && r.x + r.width as i32 <= card.x + card.width as i32,
                    "{w}: {r:?} outside {card:?}"
                );
            }
        }
        // The narrow video drops the volume slider, as the web's container
        // query does below 260 px.
        let volume = c
            .clip_controls(0)
            .iter()
            .any(|(k, _)| *k == Control::Clip(0, 0, Part::Volume));
        assert_eq!(volume, column >= 262, "{w}");
        let mut s = Surface::new(w, h);
        c.draw(&mut s);
    }
}

#[test]
fn nothing_is_fetched_until_play_and_then_the_note_plays_to_its_end() {
    let mut c = scene(1280, 800);
    let queue = held(&mut c);
    post(&mut c, vec![vec![upload("a", "audio/wav", true)]]);
    let mut s = Surface::new(1280, 800);
    for now in 0..5 {
        c.draw(&mut s);
        c.tick(now * 100);
    }
    assert!(c.take_action().is_none(), "drawing asks for nothing");
    assert!(c.clips.players.is_empty());
    press(&mut c, 0, 0, Part::Play);
    let Some(Action::Chat(0, Op::Play(message, file))) = c.take_action() else {
        panic!("the press asks for the file")
    };
    assert_eq!((message.as_str(), file.as_str()), ("m0", "a"));
    assert!(state(&c, "a").loading);
    // A second press while it comes asks again for nothing.
    press(&mut c, 0, 0, Part::Play);
    assert!(c.take_action().is_none());
    arrive(&mut c, "a", Ok(Source::Sound(wave(0.3))));
    assert!(state(&c, "a").playing && !state(&c, "a").loading);
    run(&mut c, &queue, |c| !state(c, "a").playing);
    assert_eq!(state(&c, "a").position, 0., "the end rewinds");
    run(&mut c, &queue, |c| {
        c.clips.players["a"].clip.peaks.is_some()
    });
    assert!((state(&c, "a").duration - 0.3).abs() < 1e-6);
    // Played again, nothing is fetched.
    press(&mut c, 0, 0, Part::Play);
    assert!(c.take_action().is_none());
    assert!(state(&c, "a").playing);
}

#[test]
fn a_sounds_shape_and_length_are_known_before_it_plays() {
    let mut c = scene(1280, 800);
    let (wants, _kept) = Wants::new();
    c.sound_wants(wants.clone());
    let large = Attachment {
        size: MAX_WAVE + 1,
        ..upload("b", "audio/wav", false)
    };
    let files = [upload("a", "audio/wav", false), large];
    post(&mut c, vec![files.into(), vec![video("v", 640, 360, 9.)]]);
    c.tick(0);
    assert_eq!(wants.list(), ["a"]);
    let wave = Wave {
        peaks: vec![0.5; 56],
        seconds: 9.,
    };
    c.wave("a".into(), Some(wave.clone()));
    c.tick(100);
    assert!(wants.list().is_empty() && c.take_action().is_none());
    let peaks = |c: &ChatScene| c.clips.players["a"].clip.peaks.clone();
    assert_eq!(state(&c, "a").duration, 9.);
    assert_eq!(peaks(&c), Some(wave.peaks.clone()));
    // Back in the channel, it is not measured again.
    c.clips.players.clear();
    c.tick(200);
    assert!(wants.list().is_empty());
    assert_eq!(peaks(&c), Some(wave.peaks));
}

#[test]
fn nothing_is_asked_about_a_sound_on_its_way() {
    let mut c = scene(1280, 800);
    let (wants, _kept) = Wants::new();
    c.sound_wants(wants.clone());
    let sent = |id: &str| Wire {
        id: id.into(),
        attachments: vec![upload("a", "audio/wav", false)],
        ..Default::default()
    };
    post_as(&mut c, vec![sent("outgoing-1")]);
    c.tick(0);
    press(&mut c, 0, 0, Part::Play);
    press(&mut c, 0, 0, Part::Download);
    assert!(wants.list().is_empty() && c.take_action().is_none());
    assert_eq!(c.save_of("a"), None);
    post_as(&mut c, vec![sent("m1")]);
    c.tick(100);
    assert_eq!(wants.list(), ["a"]);
}

#[test]
fn pause_seek_end_and_error_follow_the_web_controls() {
    let mut c = scene(1280, 800);
    let queue = held(&mut c);
    post(
        &mut c,
        vec![
            vec![upload("a", "audio/wav", false)],
            vec![upload("b", "audio/wav", false)],
        ],
    );
    press(&mut c, 0, 0, Part::Play);
    c.take_action();
    arrive(&mut c, "a", Ok(Source::Sound(wave(1.))));
    // Played a little, and measured, so its length is known.
    run(&mut c, &queue, |c| {
        state(c, "a").position > 0.1 && c.clips.players["a"].clip.peaks.is_some()
    });
    // Pause holds the place.
    press(&mut c, 0, 0, Part::Play);
    let held_at = state(&c, "a").position;
    assert!(!state(&c, "a").playing);
    // A press on the waveform while paused moves the place without playing.
    let wave_rect = part(&c, 0, 0, Part::Seek);
    let x = wave_rect.x + (wave_rect.width as f64 * 0.75) as i32;
    c.event(Event::Move(x, wave_rect.y + 5), 0);
    c.event(Event::Down, 0);
    assert_eq!(
        state(&c, "a").position,
        held_at,
        "the file moves on release"
    );
    c.event(Event::Up, 0);
    assert!((state(&c, "a").position - 0.75).abs() < 0.02);
    assert!(!state(&c, "a").playing);
    // The keyboard: five seconds a step, clamped to the length, and Home.
    assert_eq!(c.focus.focused, Some(Control::Clip(0, 0, Part::Seek)));
    c.event(Event::Key(Key::Right), 0);
    assert_eq!(state(&c, "a").position, 1.);
    c.event(Event::Key(Key::Home), 0);
    assert_eq!(state(&c, "a").position, 0.);
    // The volume: a step of one percent, and mute keeps the level.
    c.focus.focused = Some(Control::Clip(0, 0, Part::Volume));
    c.event(Event::Key(Key::PageDown), 0);
    c.event(Event::Key(Key::Left), 0);
    assert!((state(&c, "a").volume() - 0.89).abs() < 1e-9);
    press(&mut c, 0, 0, Part::Mute);
    assert_eq!(state(&c, "a").volume(), 0.);
    press(&mut c, 0, 0, Part::Mute);
    assert!((state(&c, "a").volume() - 0.89).abs() < 1e-9);
    // A file that cannot be read turns play off and keeps the download.
    press(&mut c, 1, 0, Part::Play);
    c.take_action();
    arrive(
        &mut c,
        "b",
        Ok(Source::Sound(Arc::from(&b"not a sound"[..]))),
    );
    run(&mut c, &queue, |c| state(c, "b").failed);
    let parts: Vec<Part> = c
        .clip_controls(1)
        .into_iter()
        .map(|(k, _)| match k {
            Control::Clip(_, _, p) => p,
            _ => unreachable!(),
        })
        .collect();
    assert_eq!(parts, vec![Part::Download]);
    press(&mut c, 1, 0, Part::Download);
    assert!(
        matches!(c.take_action(), Some(Action::Chat(0, Op::Download(m, f))) if m == "m1" && f == "b")
    );
}

#[test]
fn a_lost_or_refused_fetch_leaves_play_for_another_try() {
    let mut c = scene(1280, 800);
    held(&mut c);
    post(&mut c, vec![vec![upload("a", "audio/ogg", true)]]);
    press(&mut c, 0, 0, Part::Play);
    c.take_action();
    arrive(&mut c, "a", Err("Brak połączenia."));
    assert!(state(&c, "a").fetch_failed && !state(&c, "a").failed);
    press(&mut c, 0, 0, Part::Play);
    assert!(matches!(
        c.take_action(),
        Some(Action::Chat(0, Op::Play(..)))
    ));
    // The worker turns the ask away before it begins.
    c.chat_result(0, ResultView::Error("Zajęte."));
    assert!(state(&c, "a").fetch_failed && !state(&c, "a").loading);
    // A file this client will not play is no use trying again.
    press(&mut c, 0, 0, Part::Play);
    c.take_action();
    arrive(&mut c, "a", Err(media::fetch::UNPLAYABLE));
    assert!(state(&c, "a").failed);
}

#[test]
fn two_files_play_at_once_as_on_the_web() {
    let mut c = scene(1280, 800);
    let queue = held(&mut c);
    post(
        &mut c,
        vec![
            vec![upload("a", "audio/wav", true)],
            vec![upload("b", "audio/wav", true)],
        ],
    );
    for (i, id) in [(0, "a"), (1, "b")] {
        press(&mut c, i, 0, Part::Play);
        c.take_action();
        arrive(&mut c, id, Ok(Source::Sound(wave(2.))));
    }
    run(&mut c, &queue, |c| state(c, "a").position > 0.05);
    assert!(state(&c, "a").playing && state(&c, "b").playing);
    press(&mut c, 0, 0, Part::Play);
    assert!(!state(&c, "a").playing && state(&c, "b").playing);
}

#[test]
fn a_sound_out_of_sight_plays_without_drawing() {
    let mut c = scene(1280, 800);
    let queue = held(&mut c);
    let mut files = vec![vec![]; 60];
    files[0].push(upload("a", "audio/wav", true));
    files[59].push(upload("b", "audio/wav", true));
    post(&mut c, files);
    // Measured, but not played.
    let known = Wave {
        peaks: vec![0.5; 56],
        seconds: 2.,
    };
    c.wave("b".into(), Some(known));
    c.scroll_by(i64::MIN);
    press(&mut c, 0, 0, Part::Play);
    c.take_action();
    arrive(&mut c, "a", Ok(Source::Sound(wave(2.))));
    run(&mut c, &queue, |c| state(c, "a").position > 0.05);
    // Whether the next steps of the sound's time ask for a frame.
    let draws = |c: &mut ChatScene| {
        let (from, started) = (state(c, "a").position, Instant::now());
        let mut asked = false;
        while state(c, "a").position < from + 0.05 {
            assert!(started.elapsed() < Duration::from_secs(10), "timed out");
            {
                let mut q = queue.lock().unwrap();
                let n = q.len().min(960);
                q.drain(..n);
            }
            let at = c.next_check().unwrap();
            assert!(c.next_frame().is_none() && !c.recheck(at - 1));
            asked |= c.recheck(at);
            std::thread::sleep(Duration::from_millis(1));
        }
        asked
    };
    assert!(draws(&mut c));
    c.scroll_by(i64::MAX);
    assert!(!draws(&mut c));
    c.scroll_by(i64::MIN);
    assert!(draws(&mut c));
}

#[test]
fn a_sound_keeps_the_computer_on_until_its_end() {
    let mut c = scene(1280, 800);
    let queue = held(&mut c);
    post(&mut c, vec![vec![upload("a", "audio/wav", true)]]);
    let heard = Need {
        computer: true,
        display: false,
    };
    assert_eq!(c.awake(true, false), Need::default());
    press(&mut c, 0, 0, Part::Play);
    c.take_action();
    assert_eq!(c.awake(true, false), Need::default());
    arrive(&mut c, "a", Ok(Source::Sound(wave(0.2))));
    assert_eq!(c.awake(true, false), heard);
    // It is heard from a window that does not show, too.
    assert_eq!(c.awake(false, false), heard);
    let f = c.clip_attachment("a").unwrap();
    c.clip_player(&f).clip.toggle_mute();
    assert_eq!(c.awake(true, false), Need::default());
    c.clip_player(&f).clip.toggle_mute();
    assert_eq!(c.awake(true, false), heard);
    // Nobody follows the player here, as in a window that does not show.
    let started = Instant::now();
    while c.awake(false, false) == heard {
        assert!(started.elapsed() < Duration::from_secs(10), "timed out");
        queue.lock().unwrap().clear();
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(c.awake(false, false), Need::default());
}

#[test]
fn a_silent_video_keeps_the_display_on_when_large_and_in_sight() {
    let watched = |c: &ChatScene| c.awake(true, false).display;
    let playing = |w, h| {
        let mut c = scene(w, h);
        let mut files = vec![vec![]; 60];
        files[59].push(video("v", 1280, 720, 9.));
        post(&mut c, files);
        c.scroll_by(i64::MAX);
        let p = c.clip_player(&c.clip_attachment("v").unwrap());
        p.clip.state.playing = true;
        assert!(!watched(&c));
        let p = c.clip_player(&c.clip_attachment("v").unwrap());
        p.clip.fixture(Some(picture(64, 36)), None);
        c
    };
    // A message's card is large in a small window only.
    assert!(!watched(&playing(1280, 800)));
    let mut c = playing(760, 480);
    assert!(watched(&c));
    assert!(!c.awake(false, false).display);
    c.scroll_by(i64::MIN);
    assert!(!watched(&c));
    c.scroll_by(i64::MAX);
    assert!(watched(&c));
    let state = |c: &mut ChatScene, playing| {
        let p = c.clip_player(&c.clip_attachment("v").unwrap());
        p.clip.state.playing = playing;
    };
    state(&mut c, false);
    assert!(!watched(&c));
    // Over the whole window it is large in any.
    let mut c = playing(1280, 800);
    let row = c.front().messages.len() - 1;
    c.clip_activate(row, 0, Part::Full);
    assert!(c.clip_fullscreen() && watched(&c));
}

#[test]
fn leaving_the_channel_stops_its_players() {
    let mut c = ChatScene::connected(
        1280,
        800,
        "Klub".into(),
        "Ja".into(),
        vec!["ogólny".into(), "wypady".into()],
    );
    let queue = held(&mut c);
    post(&mut c, vec![vec![upload("a", "audio/wav", true)]]);
    press(&mut c, 0, 0, Part::Play);
    c.take_action();
    arrive(&mut c, "a", Ok(Source::Sound(wave(2.))));
    run(&mut c, &queue, |c| state(c, "a").position > 0.02);
    c.active = 1;
    c.tick(10_000);
    assert!(c.clips.players.is_empty());
    assert_eq!(c.clip_deadline(), None);
}

#[test]
fn a_video_opens_over_the_window_and_gives_the_keyboard_back() {
    let mut c = scene(1280, 800);
    post(&mut c, vec![vec![video("v", 1280, 720, 9.)]]);
    // The tab ring reaches the picture, its bar and full screen.
    let mut reached = vec![];
    for _ in 0..40 {
        c.event(Event::Tab { reverse: false }, 0);
        if let Some(Control::Clip(0, 0, p)) = c.focus.focused {
            reached.push(p);
        }
    }
    for p in [
        Part::Surface,
        Part::Seek,
        Part::Play,
        Part::Mute,
        Part::Volume,
        Part::Full,
    ] {
        assert!(reached.contains(&p), "{p:?} in {reached:?}");
    }
    c.focus.focused = Some(Control::Clip(0, 0, Part::Full));
    c.event(Event::Key(Key::Enter), 0);
    assert!(c.clip_fullscreen());
    let tree = crate::accessibility::Snapshot::new(1., None, Some(&c));
    assert!(
        tree.items
            .iter()
            .any(|i| i.node.role() == accesskit::Role::Dialog)
    );
    let mut s = Surface::new(1280, 800);
    c.draw(&mut s);
    c.event(Event::Tab { reverse: false }, 0);
    assert_eq!(c.clips.full.as_ref().unwrap().focus, Some(Part::Surface));
    c.event(Event::Key(Key::Escape), 0);
    assert!(!c.clip_fullscreen());
    assert_eq!(c.focus.focused, Some(Control::Clip(0, 0, Part::Full)));
    c.event(Event::Key(Key::Enter), 0);
    assert!(c.clip_fullscreen());
    c.leave_fullscreen();
    assert!(!c.clip_fullscreen());
}

/// F11 in the stage's own window is that window's: the message's video goes
/// on over the whole of the main one.
#[test]
fn a_video_stays_open_as_the_stages_window_leaves_full_screen() {
    use stellarr_client::voice::{Update, fixture};
    let mut c = scene(1280, 800);
    post(&mut c, vec![vec![video("v", 1280, 720, 9.)]]);
    let mut v = fixture();
    v.select(Some(0));
    v.update(Update::Connected(1));
    c.voice = Some(v);
    c.media_action(Control::Media);
    c.media_action(Control::PopOut);
    c.focus.focused = Some(Control::Clip(0, 0, Part::Full));
    c.event(Event::Key(Key::Enter), 0);
    assert!(c.windows().popout && c.clip_fullscreen());
    c.with_popout(|c| c.media_action(Control::FullStage));
    c.with_popout(ChatScene::leave_fullscreen);
    assert!(!c.popout_fullscreen() && c.clip_fullscreen());
    c.leave_fullscreen();
    assert!(!c.clip_fullscreen());
}

#[test]
fn readers_hear_the_web_names_and_slider_values() {
    let mut c = scene(1280, 800);
    held(&mut c);
    post(
        &mut c,
        vec![vec![Attachment {
            duration_seconds: Some(stellarr_client::chat_ops::Seconds(19.)),
            ..upload("a", "audio/ogg", true)
        }]],
    );
    let tree = crate::accessibility::Snapshot::new(1., None, Some(&c));
    let find = |label: &str| {
        tree.items
            .iter()
            .find(|i| i.node.label() == Some(label))
            .unwrap_or_else(|| panic!("no {label}"))
    };
    assert_eq!(
        find("Odtwórz wiadomość głosową").node.role(),
        accesskit::Role::Button
    );
    let slider = &find("Pozycja odtwarzania: wiadomość głosową").node;
    assert_eq!(slider.role(), accesskit::Role::Slider);
    assert_eq!(slider.max_numeric_value(), Some(19.));
    assert_eq!(slider.numeric_value_step(), Some(5.));
    assert_eq!(slider.value(), Some("0:00 z 0:19"));
}

/// A reader hears why nothing plays as it happens: of a sound at once, of a
/// video when it is done with what it reads.
#[test]
fn what_does_not_play_is_announced() {
    use crate::accessibility::{Snapshot, Target, live::Line};
    use accesskit::Live;
    let mut c = scene(1280, 800);
    held(&mut c);
    post(
        &mut c,
        vec![
            vec![upload("a", "audio/ogg", true)],
            vec![video("v", 1920, 1080, 12.)],
        ],
    );
    let told = |c: &ChatScene, line: Line| {
        let mut all = Snapshot::new(1., None, Some(c)).items.into_iter();
        let node = all.find(|i| *i.target() == Target::Live(line))?.node;
        let words = node.label().or(node.value()).map(str::to_owned);
        node.live().zip(words)
    };
    press(&mut c, 0, 0, Part::Play);
    press(&mut c, 1, 0, Part::Play);
    assert!(told(&c, Line::NoSound).is_none() && told(&c, Line::NoVideo).is_none());
    arrive(&mut c, "a", Err("Brak połączenia."));
    let lost = web!("attachment.playbackError").to_owned();
    assert_eq!(
        told(&c, Line::NoSound),
        Some((Live::Assertive, lost.clone()))
    );
    arrive(&mut c, "v", Err("Brak połączenia."));
    assert_eq!(told(&c, Line::NoVideo), Some((Live::Polite, lost)));
    let players = &mut c.clips.players;
    players.get_mut("v").unwrap().clip.state.unsupported();
    let why = web!("attachment.formatUnsupported").to_owned();
    assert_eq!(told(&c, Line::NoVideo), Some((Live::Polite, why)));
}

#[test]
fn a_video_no_ffmpeg_here_reads_says_so_and_keeps_the_download() {
    let mut c = scene(1280, 800);
    held(&mut c);
    post(&mut c, vec![vec![video("v", 1920, 1080, 12.)]]);
    press(&mut c, 0, 0, Part::Play);
    c.take_action();
    c.clips
        .players
        .get_mut("v")
        .unwrap()
        .clip
        .state
        .unsupported();
    let parts: Vec<Part> = c
        .clip_controls(0)
        .into_iter()
        .map(|(k, _)| match k {
            Control::Clip(_, _, p) => p,
            _ => unreachable!(),
        })
        .collect();
    assert_eq!(parts, vec![Part::Download]);
    let tree = crate::accessibility::Snapshot::new(1., None, Some(&c));
    let labels: Vec<_> = tree.items.iter().map(|i| i.node.label()).collect();
    let download = tree
        .items
        .iter()
        .find(|i| i.node.label().is_some_and(|l| l.starts_with("Pobierz")))
        .unwrap_or_else(|| panic!("no download in {labels:?}"));
    assert_eq!(
        download.node.description(),
        Some(web!("attachment.formatUnsupported"))
    );
}

/// The colours of a made-up picture.
fn colours(w: u32, h: u32) -> Vec<u8> {
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            rgba.extend([(x * 255 / w) as u8, (y * 255 / h) as u8, 160, 255]);
        }
    }
    rgba
}
/// The same as a video would give it.
fn picture(w: u32, h: u32) -> Picture {
    Picture::from_rgba(w, h, &colours(w, h), Picture::stream_id()).unwrap()
}

#[test]
#[ignore = "writes synthetic player previews to STELLARR_PREVIEW_DIR"]
fn preview_players() {
    use std::io::Write;
    let dir = std::path::PathBuf::from(std::env::var_os("STELLARR_PREVIEW_DIR").unwrap());
    let shot = |c: &ChatScene, name: &str, w: u32, h: u32| {
        let mut s = Surface::new(w, h);
        c.draw(&mut s);
        let mut out = std::io::BufWriter::new(
            std::fs::File::create(dir.join(format!("player-{name}-{w}.ppm"))).unwrap(),
        );
        write!(out, "P6\n{w} {h}\n255\n").unwrap();
        for p in s.pixels().as_chunks::<4>().0 {
            out.write_all(&p[..3]).unwrap()
        }
    };
    for (w, h) in [(1280, 900), (420, 900)] {
        // At rest: a video's poster, a voice note half played, a sound file.
        let mut c = scene(w, h);
        held(&mut c);
        c.image("/assets/v1/poster".into(), 640, 360, colours(640, 360));
        let note = Attachment {
            duration_seconds: Some(stellarr_client::chat_ops::Seconds(19.)),
            ..upload("a1", "audio/ogg", true)
        };
        let song = Attachment {
            name: "nagranie-z-próby.mp3".into(),
            size: 3_400_000,
            duration_seconds: Some(stellarr_client::chat_ops::Seconds(184.)),
            ..upload("s1", "audio/mpeg", false)
        };
        post(
            &mut c,
            vec![vec![video("v1", 1280, 720, 42.)], vec![note], vec![song]],
        );
        let peaks: Vec<f32> = (0..media::peaks::BAR_COUNT)
            .map(|k| (0.25 + 0.75 * ((k as f32 * 0.37).sin().abs())).min(1.))
            .collect();
        for (id, at, playing) in [("a1", 7.4, true), ("s1", 61., false)] {
            let p = c.clip_player(&c.clip_attachment(id).unwrap());
            p.clip.fixture(None, Some(peaks.clone()));
            p.clip.state.playing = playing;
            p.clip.state.position = at;
        }
        c.scroll_by(i64::MAX);
        shot(&c, "rest", w, h);
        // Playing: the picture with its bar under the pointer, and a file
        // that cannot be played.
        let mut c = scene(w, h);
        post(
            &mut c,
            vec![
                vec![video("v2", 1280, 720, 42.)],
                vec![video("v3", 720, 1280, 8.)],
            ],
        );
        let p = c.clip_player(&c.clip_attachment("v2").unwrap());
        p.clip.fixture(Some(picture(640, 360)), None);
        p.clip.state.playing = true;
        p.clip.state.position = 13.;
        p.clip.state.learn_duration(42.);
        let p = c.clip_player(&c.clip_attachment("v3").unwrap());
        p.clip.state.error();
        c.scroll_by(i64::MIN);
        let stage = c.clip_cards(&c.front(), 0)[0].1;
        c.event(Event::Move(stage.x + 40, stage.y + 40), 0);
        shot(&c, "playing", w, h);
        // Full screen.
        if w == 1280 {
            let of = c.room().messages[0].carried(0).unwrap();
            c.clip_use(&of, Part::Full, None);
            c.event(Event::Move(640, 700), 0);
            shot(&c, "full", w, h);
        }
    }
}
