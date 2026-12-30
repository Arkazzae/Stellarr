//! Pages through the app's own session code, with the stand-in helper of
//! `stellarr_engine::fake` on a thread instead of the engine.
use super::pump::Shared;
use super::*;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicUsize;
use stellarr_client::chat_ops::activities::{Board, Phase, State, View};
use stellarr_engine::Sandbox;
use stellarr_engine::fake::Mode as Fake;

/// The voice fixture's first room, the call `in_call` joins.
pub(super) const CALL: &str = "Przy ognisku";
const PAGE: &str = "7e6d5c4b-3a29-4817-a6b5-c4d3e2f1a0b9";
const QUIZ: &str = "4f1b2a9e-3c8d-4b7a-9e2f-1a2b3c4d5e6f";
/// How long a test waits for the stand-in, which answers in milliseconds.
const WAIT: Duration = Duration::from_secs(10);

/// A fresh folder for one test, under the temporary folder.
pub(super) fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("stellarr-page-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A scene whose pages run with `setup`, counting how often a page wakes it.
pub(super) fn scene(w: u32, h: u32, setup: Option<Setup>) -> (ChatScene, Arc<AtomicUsize>) {
    let mut c = ChatScene::connected(w, h, "Serwer".into(), "Ja".into(), vec!["ogólny".into()]);
    c.me_id("me".into());
    let woken = Arc::new(AtomicUsize::new(0));
    let count = woken.clone();
    c.activity.pages = Pages {
        setup: setup.map(Arc::new),
        wake: Some(Arc::new(move || {
            count.fetch_add(1, Ordering::SeqCst);
        })),
    };
    (c, woken)
}

/// The profiles of the helpers that run in `dir`.
pub(super) fn profiles(dir: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(dir.join("runtime")) else {
        return 0;
    };
    let profile = |e: &std::fs::DirEntry| e.file_name().to_string_lossy().starts_with("profile-");
    entries.flatten().filter(profile).count()
}

pub(super) fn page(load: u32) -> Page {
    Page {
        src: "https://chat.test/_stellarr/activities/launch/key/index.html".into(),
        cookie: None,
        origin: "https://chat.test".into(),
        permissions: vec![],
        embed_hosts: vec![],
        load,
        files: false,
        gifs: true,
        giphy: false,
    }
}

pub(super) fn playing(page: Page) -> Box<State> {
    Box::new(State {
        presence: Presence::default(),
        content: Content::Page(page),
        phase: Phase::Ready,
    })
}

pub(super) fn deliver(c: &mut ChatScene, view: View) {
    c.chat_result(7, ResultView::Activity(Box::new(view)))
}

/// Your own page, enlarged into the room column.
pub(super) fn own(c: &mut ChatScene, handle: Handle, page: Page) {
    deliver(c, View::Playing(PERSONAL.into(), handle, playing(page)));
    c.one_mut().unwrap().mode = Mode::Room;
    c.sync_body();
}

/// Connected in the voice fixture's first room, where a call's page
/// stays on the stage.
pub(super) fn in_call(c: &mut ChatScene) {
    c.voice = Some(stellarr_client::voice::fixture());
    c.activate(Control::Voice(0));
    c.voice_update(stellarr_client::voice::Update::Connected(1));
}

pub(super) fn target(c: &ChatScene, t: window::Target) -> Option<Rect> {
    let parts = c.session_parts()?;
    parts.targets.iter().find(|(k, _)| *k == t).map(|(_, r)| *r)
}

pub(super) fn click(c: &mut ChatScene, r: Rect) {
    c.event(
        Event::Move(r.x + r.width as i32 / 2, r.y + r.height as i32 / 2),
        0,
    );
    c.event(Event::Down, 0);
    c.event(Event::Up, 0);
}

pub(super) fn content(c: &ChatScene) -> Rect {
    c.session_parts().unwrap().page()
}

pub(super) fn session(c: &ChatScene) -> &Session {
    c.one().unwrap()
}

/// Draws the scene, and with `STELLARR_ACTIVITY_PPM` set keeps it there.
pub(super) fn shot(c: &ChatScene, name: &str) -> Surface {
    shot_at(c, name, 1)
}
/// [shot] on a display with `scale` pixels to each of the scene's.
pub(super) fn shot_at(c: &ChatScene, name: &str, scale: u32) -> Surface {
    let (w, h) = (c.geometry.w, c.geometry.h);
    let mut s = Surface::scaled(w, h, scale as f32);
    c.draw(&mut s);
    let (w, h) = (w * scale, h * scale);
    if let Some(dir) = std::env::var_os("STELLARR_ACTIVITY_PPM") {
        let mut out = format!("P6\n{w} {h}\n255\n").into_bytes();
        for px in s.pixels().as_chunks::<4>().0 {
            out.extend_from_slice(&px[..3])
        }
        std::fs::write(Path::new(&dir).join(format!("{name}.ppm")), out).unwrap();
    }
    s
}

pub(super) fn pixel(s: &Surface, w: u32, (x, y): (i32, i32)) -> [u8; 3] {
    let i = 4 * (y as usize * w as usize + x as usize);
    let p = &s.pixels()[i..i + 3];
    [p[0], p[1], p[2]]
}

/// Takes in what the page raised, as the app does when woken, until `done`.
pub(super) fn until(c: &mut ChatScene, what: &str, done: impl FnMut(&mut ChatScene) -> bool) {
    until_for(c, what, WAIT, done)
}

pub(super) fn until_for(
    c: &mut ChatScene,
    what: &str,
    wait: Duration,
    mut done: impl FnMut(&mut ChatScene) -> bool,
) {
    let start = Instant::now();
    loop {
        let now = c.activity.clock;
        c.receive_activity(now);
        if done(c) {
            return;
        }
        assert!(start.elapsed() < wait, "waited for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

pub(super) fn setup(c: &ChatScene) -> Arc<Setup> {
    c.activity.pages.setup.clone().unwrap()
}

/// What the latest start shares with its body.
pub(super) fn shared(c: &ChatScene) -> Arc<Shared> {
    setup(c).watch.runs.lock().unwrap().last().unwrap().clone()
}

/// The picture's colour at a point of it.
fn picture(c: &ChatScene, (x, y): (u32, u32)) -> [u8; 3] {
    let shared = shared(c);
    let p = shared.picture.lock().unwrap();
    let i = 4 * (y * p.width + x) as usize;
    [p.rgba[i], p.rgba[i + 1], p.rgba[i + 2]]
}

/// The stand-in's test pattern at a point: diagonal bands of blue, green
/// and red, 16 pixels wide.
fn band((x, y): (u32, u32)) -> [u8; 3] {
    let mut px = [0, 0, 0];
    px[2 - ((x + y) / 16 % 3) as usize] = 200;
    px
}

const WHITE: [u8; 3] = [255, 255, 255];

/// The page of start `start` was pushed a message with all of `parts`.
pub(super) fn pushed(watch: &setup::Watch, start: usize, parts: &[&str]) -> bool {
    let lines = watch.lines(start);
    lines
        .iter()
        .any(|l| l.starts_with("push {") && parts.iter().all(|p| l.contains(p)))
}

/// How often the page's frame was given the keyboard without a press.
fn entered(watch: &setup::Watch) -> usize {
    let lines = watch.lines(1);
    let of = |l: &&String| l.starts_with("push {") && l.contains(r#""keys":true"#);
    lines.iter().filter(of).count()
}

pub(super) fn loaded(c: &mut ChatScene) {
    until(c, "the page to load", |c| {
        session(c).state(c.activity.clock).is_none()
            && setup(c).watch.frames.load(Ordering::SeqCst) > 0
    });
}

#[test]
fn a_box_past_the_budget_gets_a_smaller_picture_at_the_same_page_size() {
    assert_eq!(picture_size(1280, 720, 1.0), (1280, 720, 1.0));
    assert_eq!(picture_size(1920, 1080, 1.0), (1920, 1080, 1.0));
    assert_eq!(picture_size(0, 0, 1.0), (1, 1, 1.0));
    // At the display's pixels, as far as the budget goes.
    assert_eq!(picture_size(960, 540, 2.0), (1920, 1080, 2.0));
    assert_eq!(picture_size(800, 600, 1.5), (1200, 900, 1.5));
    let (w, h, k) = picture_size(3840, 2160, 1.0);
    assert_eq!((w, h), (2048, 1152));
    assert!((k - 2048.0 / 3840.0).abs() < 1e-6);
    let (w, h, _) = picture_size(1920, 1080, 2.0);
    assert_eq!((w, h), (2048, 1152));
    for (bw, bh, scale) in [
        (2560, 1440, 1.0),
        (5000, 400, 1.0),
        (300, 4000, 1.0),
        (2049, 2049, 1.0),
        (1600, 1200, 1.25),
        (1366, 768, 1.75),
    ] {
        let (w, h, k) = picture_size(bw, bh, scale);
        assert!(w <= setup::MOST && h <= setup::MOST, "{bw}x{bh}");
        assert!(f64::from(w) * f64::from(h) <= AREA, "{bw}x{bh}");
        // The page's own box stays what the app gave it.
        assert!((w as f32 / k - bw as f32).abs() < 1.0, "{bw}x{bh}");
        assert!((h as f32 / k - bh as f32).abs() <= 1.0 / k, "{bw}x{bh}");
    }
}

#[test]
fn two_pages_share_what_one_frame_may_draw() {
    // Together within it each is as sharp as alone.
    assert_eq!(shares([0., 9e9]), [AREA, AREA]);
    assert_eq!(shares([AREA * 0.4, AREA * 0.5]), [AREA, AREA]);
    let large = [
        Rect::new(0, 0, 780, 488),
        Rect::new(0, 0, 1280, 800),
        Rect::new(0, 0, 2400, 1500),
        Rect::new(0, 0, 420, 900),
    ];
    for a in large {
        for b in large {
            for scale in [1., 1.5, 2.] {
                let [one, other] = shares([asked(a, scale), asked(b, scale)]);
                let pixels = |r, share| {
                    let (w, h, _) = placed_size(r, scale, share);
                    f64::from(w) * f64::from(h)
                };
                let both = pixels(a, one) + pixels(b, other);
                assert!(both <= AREA, "{a:?} {b:?} at {scale}: {both}");
                assert!(one >= AREA / 2. && other >= AREA / 2.);
            }
        }
    }
    // A small window beside a large stage leaves it most of the pixels.
    let [small, stage] = shares([AREA * 0.2, AREA]);
    assert_eq!((small, stage), (AREA / 2., AREA * 0.75));
}

#[test]
fn a_placed_page_lands_one_to_one_on_the_display_pixels() {
    for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
        for (x, width) in [(0, 800), (1, 801), (3, 333), (7, 641), (290, 990)] {
            let area = Rect::new(x, x / 2 + 1, width, 451);
            let device = stellarr_ui::paint::device_rect(area, scale);
            let (w, h, k) = placed_size(area, scale, AREA);
            assert_eq!((w, h), (device.width, device.height), "{area:?} at {scale}");
            // The page's own box stays what the app gave it.
            assert!(
                (w as f32 / k - width as f32).abs() < 1e-3,
                "{area:?} at {scale}"
            );
            assert!((h as f32 / k - 451.).abs() <= 1.0, "{area:?} at {scale}");
        }
    }
    // Past the budget the picture is the smaller one.
    let area = Rect::new(5, 0, 1920, 1080);
    assert_eq!(placed_size(area, 2.0, AREA), picture_size(1920, 1080, 2.0));
    assert_eq!(placed_size(Rect::new(0, 0, 0, 0), 1.5, AREA), (1, 1, 1.0));
}

#[test]
fn a_cameras_place_follows_the_box_the_page_fills() {
    let area = Rect::new(100, 50, 800, 400);
    assert_eq!(tile_box(area, [0.0, 0.0, 1.0, 1.0]), area);
    let at = [0.25, 0.5, 0.75, 1.0];
    assert_eq!(tile_box(area, at), Rect::new(300, 250, 400, 200));
    // The page's own picture past the budget is stretched over the same box.
    let big = Rect::new(0, 0, 3840, 2160);
    assert_eq!(tile_box(big, at), Rect::new(960, 1080, 1920, 1080));
    // Places side by side meet without a gap or an overlap.
    let (left, right) = ([0.0, 0.0, 1. / 3., 1.0], [1. / 3., 0.0, 1.0, 1.0]);
    for width in 797..803 {
        let area = Rect::new(7, 0, width, 100);
        let (a, b) = (tile_box(area, left), tile_box(area, right));
        assert_eq!(a.x + a.width as i32, b.x);
        assert_eq!(a.width + b.width, width);
    }
}

#[test]
fn the_engine_is_found_beside_the_app_with_its_pack() {
    let dir = folder("find");
    let exe = dir.join("app").join("MacOS");
    let (helper, pack, library) = if cfg!(windows) {
        let helper = exe.join("stellarr-engine-helper.exe");
        (helper, exe.join("engine"), "libcef.dll")
    } else if cfg!(target_os = "macos") {
        let engine = dir.join("app/Frameworks/Stellarr Engine.app/Contents");
        let library = "Chromium Embedded Framework";
        let pack = engine.join(format!("Frameworks/{library}.framework"));
        (engine.join("MacOS/stellarr-engine-helper"), pack, library)
    } else {
        let helper = exe.join("stellarr-engine-helper");
        (helper, exe.join("engine"), "libcef.so")
    };
    std::fs::create_dir_all(helper.parent().unwrap()).unwrap();
    std::fs::create_dir_all(&pack).unwrap();
    let lookup = || setup::Lookup {
        exe: Some(exe.clone()),
        downloads: Some(dir.join("home").join("Downloads")),
        ..Default::default()
    };
    assert!(Setup::at(lookup()).is_none());
    std::fs::write(helper, b"").unwrap();
    assert!(Setup::at(lookup()).is_none(), "a pack without its library");
    std::fs::write(pack.join(library), b"").unwrap();
    let found = Setup::at(lookup()).unwrap();
    // Finding it made nothing; the downloads folder comes with its first use.
    let downloads = dir.join("home").join("Downloads");
    assert!(!downloads.exists());
    assert_eq!(found.downloads(), Some(downloads.as_path()));
    assert!(downloads.is_dir());
    // A named pack wins over the one beside the app.
    let named = setup::Lookup {
        engine: Some(dir.join("other")),
        ..lookup()
    };
    assert!(Setup::at(named).is_none());
    // An installed package takes only its own helper and pack, and its word
    // on the sandbox; without one the sandbox stays off. On Windows and macOS
    // it is on whatever the package says.
    let packaged = setup::Lookup {
        helper: Some(dir.join("other").join("stellarr-engine-helper")),
        engine: Some(dir.join("other")),
        packaged: Some(setup::Packaged::read("format=deb\nsandbox=required\n")),
        ..lookup()
    };
    let found = Setup::at(packaged).unwrap();
    assert_eq!(found.sandboxed(), Sandbox::On);
    assert_eq!(found.engine(), pack);
    let always = cfg!(any(windows, target_os = "macos"));
    for (word, elsewhere) in [
        (None, Sandbox::Off),
        (Some(""), Sandbox::Off),
        (Some("sandbox=try"), Sandbox::Try),
    ] {
        let found = Setup::at(setup::Lookup {
            packaged: word.map(setup::Packaged::read),
            ..lookup()
        });
        let expected = if always { Sandbox::On } else { elsewhere };
        assert_eq!(found.unwrap().sandboxed(), expected, "{word:?}");
    }
    // The AppImage tries it, and runs without it where the system refuses.
    assert_eq!(
        setup::Packaged::read("format=appimage\nsandbox=try\n").sandbox,
        Sandbox::Try
    );
    assert_eq!(
        setup::Packaged::read("format=rpm\nsandbox=optional\n"),
        setup::Packaged::default()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_activity_in_the_appimage_runs_where_the_system_has_no_sandbox_for_it() {
    let dir = folder("no-sandbox");
    let mut appimage = Setup::fake(Fake::Refused, &dir, WAIT);
    appimage.sandbox = Sandbox::Try;
    let (mut c, _) = scene(1280, 760, Some(appimage));
    let (handle, _rx, _calls) = Handle::page_fixture("room-1", PAGE, "Tablica");
    own(&mut c, handle, page(0));
    loaded(&mut c);
    drop(c);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_page_paints_answers_its_room_and_hears_the_app() {
    let dir = folder("normal");
    let (mut c, _) = scene(1280, 760, Some(Setup::fake(Fake::Normal, &dir, WAIT)));
    let (handle, _rx, mut calls) = Handle::page_fixture("room-1", PAGE, "Tablica");
    own(&mut c, handle, page(0));
    assert_eq!(c.activity_mode(), Some(Mode::Room));
    loaded(&mut c);
    let watch = setup(&c).watch.clone();
    let area = content(&c);
    // The picture is the box itself, at scale 1.
    until(&mut c, "a picture of the box", |_| {
        *watch.size.lock().unwrap() == (area.width, area.height)
    });
    let s = shot(&c, "page-room");
    for at in [(2, 2), (20, 0), (40, 0), (300, 200)] {
        let screen = (area.x + at.0 as i32, area.y + at.1 as i32);
        assert_eq!(pixel(&s, 1280, screen), band(at), "{at:?}");
    }
    // The page's first question reaches the room; the answer goes back.
    let mut call = None;
    until(&mut c, "the page's call", |_| {
        call = call.take().or_else(|| calls.try_next());
        call.is_some()
    });
    let (body, reply) = call.unwrap();
    assert!(body.contains(r#""op":"open""#), "{body}");
    reply(true, r#"{"ok":1}"#.into());
    until(&mut c, "the answer", |_| {
        watch.said(1, r#"reply true {"ok":1}"#)
    });
    // Once loaded the page hears its volume again, and every change.
    until(&mut c, "the volume", |_| {
        pushed(&watch, 1, &[r#""volume":1.0"#])
    });
    let sound = target(&c, window::Target::Sound).unwrap();
    click(&mut c, sound);
    until(&mut c, "the mute", |_| {
        pushed(&watch, 1, &[r#""volume":0.0"#])
    });
    // Full screen: the dock shows a moment, and the page is told.
    let full = target(&c, window::Target::Full).unwrap();
    click(&mut c, full);
    assert_eq!(c.activity_mode(), Some(Mode::Full));
    let dock = |held: bool, visible: bool| {
        let height = if visible { 66 } else { 0 };
        let parts = [
            r#""fullscreen":true"#.to_string(),
            format!(r#""held":{held}"#),
            format!(r#""visible":{visible}"#),
            format!(r#""height":{height}"#),
        ];
        pushed(&watch, 1, &parts.each_ref().map(String::as_str))
    };
    until(&mut c, "the dock", |_| dock(false, true));
    // The page keeps the edge: the dock drops at once, and the page hears it.
    {
        let shared = shared(&c);
        let mut status = shared.status();
        status.held = true;
        status.changed = true;
    }
    assert!(c.receive_activity(c.activity.clock));
    assert!(!session(&c).dock);
    assert!(session(&c).body.holds_edge());
    until(&mut c, "the hold", |_| dock(true, false));
    // It asks to see the dock: the dock shows a moment, the hold set aside.
    shared(&c).note(Note::Peek);
    assert!(c.receive_activity(c.activity.clock));
    assert!(session(&c).dock && !session(&c).body.holds_edge());
    until(&mut c, "the peek", |_| dock(true, true));
    // Asked again at once, it waits its turn.
    let clock = c.activity.clock;
    c.activity_tick(clock + 3000);
    assert!(!session(&c).dock);
    shared(&c).note(Note::Peek);
    c.receive_activity(c.activity.clock);
    assert!(!session(&c).dock);
    c.event(Event::Key(Key::Escape), 0);
    assert_eq!(c.activity_mode(), Some(Mode::Room));
    // A saved download is the app's notice; nothing is opened.
    shared(&c).note(Note::Saved("wynik.png".into()));
    until(&mut c, "the notice", |c| c.activity.notice.is_some());
    assert!(
        c.activity
            .notice
            .as_ref()
            .unwrap()
            .text
            .contains("wynik.png")
    );
    // The second of 440 Hz the stand-in sends at once goes to one game tap,
    // which keeps its newest 200 ms at the level the page then had, and that
    // far behind plays only the last 40 ms.
    until(&mut c, "the sound", |_| {
        watch.audio.load(Ordering::SeqCst) == 100
    });
    let tap = {
        let sounds = shared(&c).sounds.lock().unwrap().clone();
        assert_eq!(sounds.len(), 1);
        sounds.into_iter().next().unwrap()
    };
    until(&mut c, "the end of the sound", |_| tap.ended());
    assert_eq!(tap.queued(), Duration::from_millis(200));
    assert_eq!(tap.gain(), 1.);
    let mut frame = [[0.; 2]; stellarr_client::voice::tap::FRAME];
    assert!(tap.mix(&mut frame));
    for (i, [left, right]) in frame.iter().enumerate() {
        let t = (46_080 + i) as f32 / 48000.0;
        let tone = (std::f32::consts::TAU * 440.0 * t).sin() * 0.5;
        assert!((left - tone).abs() < 1e-6, "{i}: {left} against {tone}");
        assert_eq!(left, right);
    }
    drop(c);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_page_follows_the_pointer_in_the_room_and_in_full_screen() {
    let dir = folder("pointer");
    let (mut c, _) = scene(1280, 760, Some(Setup::fake(Fake::Normal, &dir, WAIT)));
    let (handle, _rx, _calls) = Handle::page_fixture("room-1", PAGE, "Tablica");
    own(&mut c, handle, page(0));
    loaded(&mut c);
    let area = content(&c);
    let watch = setup(&c).watch.clone();
    until(&mut c, "a picture of the box", |_| {
        *watch.size.lock().unwrap() == (area.width, area.height)
    });
    // The stand-in marks where it was told the pointer is, in its picture.
    c.event(Event::Move(area.x + 30, area.y + 40), 0);
    until(&mut c, "the mark", |c| picture(c, (30, 40)) == WHITE);
    let s = shot(&c, "page-room-pointer");
    assert_eq!(pixel(&s, 1280, (area.x + 30, area.y + 40)), WHITE);
    // Its right half shows a hand.
    let right = (area.x + area.width as i32 - 40, area.y + 40);
    c.event(Event::Move(right.0, right.1), 0);
    until(&mut c, "the hand", |c| {
        c.activity_cursor() == Some(Cursor::Pointer)
    });
    // Full screen gives the page the whole window.
    let full = target(&c, window::Target::Full).unwrap();
    click(&mut c, full);
    let whole = content(&c);
    assert_eq!(whole, Rect::new(0, 0, 1280, 760));
    until(&mut c, "a picture of the window", |_| {
        *watch.size.lock().unwrap() == (1280, 760)
    });
    c.event(Event::Move(300, 200), 0);
    until(&mut c, "the mark", |c| picture(c, (300, 200)) == WHITE);
    let s = shot(&c, "page-full-pointer");
    assert_eq!(pixel(&s, 1280, (300, 200)), WHITE);
    // A wheel step down scrolls the page down: CEF counts up.
    c.event(Event::Scroll(42), 0);
    until(&mut c, "the wheel", |_| {
        watch.said(1, "wheel 300 200 0 -42")
    });
    drop(c);
    let _ = std::fs::remove_dir_all(&dir);
}

/// What a finger's tap is to the app's own surfaces.
fn tap(c: &mut ChatScene, (x, y): (i32, i32)) {
    for event in [Event::Move(x, y), Event::Down, Event::Up, Event::Leave] {
        c.event(event, 0);
    }
}

#[test]
fn a_page_has_the_fingers_that_land_on_it() {
    let dir = folder("fingers");
    let (mut c, _) = scene(1280, 760, Some(Setup::fake(Fake::Normal, &dir, WAIT)));
    in_call(&mut c);
    let (handle, _rx, _calls) = Handle::page_fixture("room-1", PAGE, "Tablica");
    deliver(&mut c, View::Playing(CALL.into(), handle, playing(page(0))));
    loaded(&mut c);
    let watch = setup(&c).watch.clone();
    let area = content(&c);
    let at = |x: f64, y: f64| (f64::from(area.x) + x, f64::from(area.y) + y);
    until(&mut c, "a picture of the slot", |_| {
        *watch.size.lock().unwrap() == (area.width, area.height)
    });
    c.pointed_by_finger(true);
    // Two on the page, each under its own number until it lifts, off the
    // page too. One beside the page is the app's.
    let beside = (f64::from(area.x) - 4., f64::from(area.y) + 10.);
    assert!(!c.page_finger(70, Contact::Lands, beside));
    assert!(!c.page_finger(70, Contact::Moves, at(10., 10.)));
    assert!(c.page_finger(71, Contact::Lands, at(30.5, 40.)));
    assert!(c.page_finger(72, Contact::Lands, at(60., 40.)));
    assert!(c.page_finger(71, Contact::Moves, at(-9., 41.25)));
    assert!(c.page_finger(71, Contact::Lifts, at(-9., 41.25)));
    assert!(c.page_finger(73, Contact::Lands, at(31., 42.)));
    assert!(c.page_finger(72, Contact::Goes, at(60., 40.)));
    assert!(!c.page_finger(72, Contact::Moves, at(60., 40.)));
    let told = [
        "finger 0 Down 30.5 40",
        "finger 1 Down 60 40",
        "finger 0 Move -9 41.25",
        "finger 0 Up -9 41.25",
        "finger 0 Down 31 42",
        "finger 1 Cancel 60 40",
    ];
    let fingers = |w: &setup::Watch| {
        let mut lines = w.lines(1);
        lines.retain(|l| l.starts_with("finger "));
        lines
    };
    until(&mut c, "the fingers", |_| fingers(&watch).len() >= 6);
    assert_eq!(fingers(&watch), told);
    // A tap gives the page the keyboard. The engine makes its press of the
    // touches, so none goes there beside them.
    assert!(!session(&c).body.focused());
    let (x, y) = at(31., 42.);
    tap(&mut c, (x as i32, y as i32));
    assert!(c.shell.stage.slot.keys && !c.slot_held());
    until(&mut c, "the focus", |_| watch.said(1, "focus true"));
    assert_ne!(picture(&c, (31, 42)), WHITE);
    assert_eq!(fingers(&watch).len(), 6);
    // Out of sight the page loses the finger still on it.
    c.leave_call_view();
    c.sync_body();
    until(&mut c, "the loss", |_| {
        watch.said(1, "finger 0 Cancel 31 42")
    });
    assert!(!c.page_finger(73, Contact::Lifts, at(31., 42.)));
    drop(c);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn keys_reach_a_page_only_while_it_has_the_focus() {
    let dir = folder("keys");
    let (mut c, _) = scene(1280, 760, Some(Setup::fake(Fake::Normal, &dir, WAIT)));
    let (handle, _rx, _calls) = Handle::page_fixture("room-1", PAGE, "Tablica");
    own(&mut c, handle, page(0));
    loaded(&mut c);
    let watch = setup(&c).watch.clone();
    let typed = |w: &setup::Watch| w.lines(1).iter().filter(|l| l.starts_with("key ")).count();
    // The activity has the keyboard, the page not yet.
    c.event(Event::Text("a".into()), 0);
    let area = content(&c);
    click(&mut c, Rect::new(area.x + 50, area.y + 50, 1, 1));
    until(&mut c, "the focus", |_| watch.said(1, "focus true"));
    assert_eq!(typed(&watch), 0);
    assert_eq!(session(&c).focus, Some(window::Target::Body));
    c.event(Event::Text("a".into()), 0);
    until(&mut c, "the key", |_| watch.said(1, "key Up 65 97 0"));
    let lines = watch.lines(1);
    let a: Vec<_> = lines.iter().filter(|l| l.starts_with("key ")).collect();
    assert_eq!(
        a,
        ["key Down 65 97 0", "key Char 97 97 0", "key Up 65 97 0"]
    );
    c.event(Event::Key(Key::Backspace), 0);
    until(&mut c, "Backspace", |_| watch.said(1, "key Up 8 0 0"));
    // Esc is the app's: the page loses the focus and hears no key.
    c.event(Event::Key(Key::Escape), 0);
    until(&mut c, "the blur", |_| watch.said(1, "focus false"));
    let before = typed(&watch);
    c.event(Event::Text("b".into()), 0);
    c.event(Event::Key(Key::Enter), 0);
    std::thread::sleep(Duration::from_millis(100));
    c.receive_activity(0);
    assert_eq!(typed(&watch), before);
    // Tab enters the page and moves its focus; where it goes comes later.
    click(&mut c, Rect::new(area.x + 50, area.y + 50, 1, 1));
    c.event(Event::Tab { reverse: false }, 0);
    assert_eq!(session(&c).focus, Some(window::Target::Body));
    assert!(session(&c).body.focused());
    until(&mut c, "the Tab", |_| watch.said(1, "key Up 9 0 0"));
    c.event(Event::Tab { reverse: true }, 0);
    until(&mut c, "Shift+Tab", |_| watch.said(1, "key Up 9 0 2"));
    // The page's focus went past its last stop: the page keeps the keyboard
    // and starts over.
    let once = entered(&watch);
    shared(&c).note(Note::Left);
    c.receive_activity(0);
    assert_eq!(session(&c).focus, Some(window::Target::Body));
    assert!(session(&c).body.focused());
    until(&mut c, "the start", |_| entered(&watch) > once);
    // In full screen the dock stays away for it.
    let full = target(&c, window::Target::Full).unwrap();
    click(&mut c, full);
    let clock = c.activity.clock;
    c.activity_tick(clock + 3000);
    click(&mut c, Rect::new(400, 300, 1, 1));
    shared(&c).note(Note::Left);
    c.receive_activity(0);
    assert!(session(&c).body.focused() && !session(&c).dock);
    // An input method composes in the page and commits there.
    click(&mut c, Rect::new(400, 300, 1, 1));
    c.event(Event::Preedit("ni".into()), 0);
    c.event(Event::Preedit(String::new()), 0);
    c.event(Event::Text("你好".into()), 0);
    until(&mut c, "the commit", |_| watch.said(1, "commit 你好"));
    assert!(watch.said(1, "compose ni 2") && watch.said(1, "cancel"));
    drop(c);
    let _ = std::fs::remove_dir_all(&dir);
}

fn raw(code: &str, key: Option<&str>, down: bool, repeat: bool) -> Event {
    Event::Raw(RawKey {
        code: code.into(),
        key: key.map(String::from),
        down,
        repeat,
        modifiers: 0,
    })
}

#[test]
fn held_keys_reach_a_page_as_they_are_and_come_up_when_it_loses_them() {
    let dir = folder("raw");
    let (mut c, _) = scene(1280, 760, Some(Setup::fake(Fake::Normal, &dir, WAIT)));
    let (handle, _rx, _calls) = Handle::page_fixture("room-1", PAGE, "Tablica");
    own(&mut c, handle, page(0));
    loaded(&mut c);
    let watch = setup(&c).watch.clone();
    let keys = |w: &setup::Watch| -> Vec<String> {
        w.lines(1)
            .into_iter()
            .filter(|l| l.starts_with("key "))
            .collect()
    };
    assert!(!c.wants_raw_keys());
    let area = content(&c);
    click(&mut c, Rect::new(area.x + 50, area.y + 50, 1, 1));
    until(&mut c, "the focus", |_| watch.said(1, "focus true"));
    assert!(c.wants_raw_keys());
    // W held: down with what it types, the system's repeat, no up yet.
    c.event(raw("KeyW", Some("w"), true, false), 0);
    c.event(Event::Text("w".into()), 0);
    c.event(raw("KeyW", Some("w"), true, true), 0);
    c.event(Event::Text("w".into()), 0);
    let repeat = modifiers::IS_REPEAT;
    until(&mut c, "the repeat", |_| {
        watch.said(1, &format!("key Down 87 119 {repeat}"))
    });
    until(&mut c, "its characters", |_| keys(&watch).len() == 4);
    assert_eq!(
        keys(&watch),
        [
            "key Down 87 119 0",
            "key Char 119 119 0",
            format!("key Down 87 119 {repeat}").as_str(),
            "key Char 119 119 0",
        ]
    );
    // What a press means besides goes nowhere; Enter still types its line.
    c.event(raw("Enter", None, true, false), 0);
    c.event(Event::Key(Key::Enter), 0);
    c.event(raw("Enter", None, false, false), 0);
    until(&mut c, "Enter", |_| watch.said(1, "key Up 13 0 0"));
    let enter: Vec<_> = keys(&watch).into_iter().skip(4).collect();
    assert_eq!(
        enter,
        ["key Down 13 0 0", "key Char 13 13 0", "key Up 13 0 0"]
    );
    // A paste is one, words on the clipboard or not.
    c.event(Event::Paste("wklejone".into()), 0);
    c.event(Event::Paste(String::new()), 0);
    until(&mut c, "the paste", |_| {
        watch.said(1, "paste wklejone") && watch.said(1, "paste ")
    });
    // An up for a key that went down elsewhere is not passed on.
    c.event(raw("KeyQ", Some("q"), false, false), 0);
    // Esc takes the keyboard back: W comes up before the page loses it.
    c.event(Event::Key(Key::Escape), 0);
    until(&mut c, "the blur", |_| watch.said(1, "focus false"));
    let lines = watch.lines(1);
    let up = lines.iter().position(|l| l == "key Up 87 119 0").unwrap();
    let blur = lines.iter().position(|l| l == "focus false").unwrap();
    assert!(up < blur);
    assert!(!lines.iter().any(|l| l.starts_with("key Up 81")));
    assert!(!c.wants_raw_keys());
    // Its own release later finds nothing down.
    c.event(raw("KeyW", Some("w"), false, false), 0);
    std::thread::sleep(Duration::from_millis(100));
    c.receive_activity(0);
    assert_eq!(
        watch
            .lines(1)
            .iter()
            .filter(|l| *l == "key Up 87 119 0")
            .count(),
        1
    );
    drop(c);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_page_holds_the_pointer_goes_full_screen_and_copies() {
    let dir = folder("lock");
    let (mut c, _) = scene(1280, 760, Some(Setup::fake(Fake::Normal, &dir, WAIT)));
    let (handle, _rx, _calls) = Handle::page_fixture("room-1", PAGE, "Tablica");
    own(&mut c, handle, page(0));
    loaded(&mut c);
    let watch = setup(&c).watch.clone();
    let area = content(&c);
    let inside = Rect::new(area.x + 50, area.y + 50, 1, 1);
    let ask = |c: &mut ChatScene, what: &str| c.event(Event::Text(format!("fake:{what}")), 0);
    // Asked before the page has the keyboard: refused.
    shared(&c).note(Note::PointerLock(true));
    c.receive_activity(0);
    assert!(!c.pointer_lock());
    until(&mut c, "the refusal", |_| watch.said(1, "lock false"));
    // The page asks after a press; the app holds the pointer and says so.
    click(&mut c, inside);
    ask(&mut c, "lock");
    until(&mut c, "the request", |c| c.pointer_lock());
    c.pointer_held(true);
    until(&mut c, "the answer", |_| watch.said(1, "lock true"));
    c.pointer_motion(2.0, -1.5);
    until(&mut c, "the motion", |_| watch.said(1, "motion 2 -1.5"));
    // The pointer stays where it was for the page.
    let moves = |w: &setup::Watch| {
        w.lines(1)
            .iter()
            .filter(|l| l.starts_with("pointer"))
            .count()
    };
    let before = moves(&watch);
    c.event(Event::Move(area.x + 300, area.y + 200), 0);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(moves(&watch), before);
    // Esc gives the pointer back and does nothing else.
    assert!(c.event(Event::Key(Key::Escape), 0));
    assert!(!c.pointer_lock());
    until(&mut c, "the release", |_| {
        watch.lines(1).iter().filter(|l| *l == "lock false").count() == 2
    });
    assert!(session(&c).body.focused());
    // The page lets go itself.
    ask(&mut c, "lock");
    until(&mut c, "the request", |c| c.pointer_lock());
    c.pointer_held(true);
    ask(&mut c, "unlock");
    until(&mut c, "the page letting go", |c| !c.pointer_lock());
    // The window losing the focus gives it back too.
    ask(&mut c, "lock");
    until(&mut c, "the request", |c| c.pointer_lock());
    c.pointer_held(true);
    c.event(Event::Blur, 0);
    assert!(!c.pointer_lock());

    // The page's own full screen takes the activity's along, and back.
    ask(&mut c, "full");
    until(&mut c, "full screen", |c| {
        c.activity_mode() == Some(Mode::Full)
    });
    ask(&mut c, "windowed");
    until(&mut c, "back", |c| c.activity_mode() == Some(Mode::Room));
    // Leaving the activity's full screen takes the page out of its own.
    ask(&mut c, "full");
    until(&mut c, "full screen", |c| {
        c.activity_mode() == Some(Mode::Full)
    });
    c.event(Event::Key(Key::Escape), 0);
    assert_eq!(c.activity_mode(), Some(Mode::Room));
    until(&mut c, "the page told", |_| {
        watch.said(1, "leave-fullscreen")
    });
    // Full screen the person chose stays when the page leaves its own.
    let full = target(&c, window::Target::Full).unwrap();
    click(&mut c, full);
    click(&mut c, Rect::new(400, 300, 1, 1));
    shared(&c).note(Note::Fullscreen(true));
    shared(&c).note(Note::Fullscreen(false));
    c.receive_activity(0);
    assert_eq!(c.activity_mode(), Some(Mode::Full));

    // What the page copies right after a press reaches the clipboard.
    let _ = c.take_action();
    ask(&mut c, "copy kopia ą");
    until(&mut c, "the copy", |c| {
        c.take_action() == Some(Action::Copy("kopia ą".into()))
    });
    // Not once the page has lost the keyboard.
    c.event(Event::Key(Key::Escape), 0);
    c.event(Event::Key(Key::Escape), 0);
    assert!(!session(&c).body.focused());
    shared(&c).note(Note::Copied("później".into()));
    c.receive_activity(0);
    assert_eq!(c.take_action(), None);
    drop(c);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_page_on_the_stage_takes_its_keyboard_and_gives_it_back() {
    let dir = folder("stage");
    let (mut c, _) = scene(1280, 760, Some(Setup::fake(Fake::Normal, &dir, WAIT)));
    in_call(&mut c);
    let (handle, _rx, _calls) = Handle::page_fixture("room-1", PAGE, "Tablica");
    deliver(&mut c, View::Playing(CALL.into(), handle, playing(page(0))));
    assert_eq!(c.activity_mode(), Some(Mode::Stage));
    loaded(&mut c);
    let watch = setup(&c).watch.clone();
    let typed = |w: &setup::Watch| w.lines(1).iter().filter(|l| l.starts_with("key ")).count();
    // The page stands in the stage's part for it, at scale 1.
    let slot = c.activity_slot().unwrap();
    let area = content(&c);
    let part = Rect::new(slot.x, slot.y, slot.width, slot.height);
    assert_eq!(area, page_rect(part));
    until(&mut c, "a picture of the slot", |_| {
        *watch.size.lock().unwrap() == (area.width, area.height)
    });
    // The pointer over the slot reaches the page at its place there.
    c.event(Event::Move(area.x + 30, area.y + 40), 0);
    until(&mut c, "the mark", |c| picture(c, (30, 40)) == WHITE);
    let s = shot(&c, "page-stage");
    assert_eq!(pixel(&s, 1280, (area.x + 30, area.y + 40)), WHITE);
    // The stage's keyboard is not the page's until a press gives it.
    c.event(Event::Text("a".into()), 0);
    c.event(Event::Down, 0);
    c.event(Event::Up, 0);
    assert!(c.shell.stage.slot.keys);
    until(&mut c, "the focus", |_| watch.said(1, "focus true"));
    assert_eq!(typed(&watch), 0);
    c.event(Event::Text("a".into()), 0);
    until(&mut c, "the key", |_| watch.said(1, "key Up 65 97 0"));
    // Tab moves within the page; where its focus goes comes later.
    c.event(Event::Tab { reverse: false }, 0);
    assert!(c.shell.stage.slot.keys);
    until(&mut c, "the Tab", |_| watch.said(1, "key Up 9 0 0"));
    // Past its last stop the page starts over.
    assert_eq!(entered(&watch), 0);
    shared(&c).note(Note::Left);
    c.receive_activity(0);
    assert!(c.shell.stage.slot.keys && session(&c).body.focused());
    until(&mut c, "the start", |_| entered(&watch) == 1);
    // Escape gives the keyboard back to the stage.
    c.event(Event::Key(Key::Escape), 0);
    assert!(!c.shell.stage.slot.keys && !session(&c).body.focused());
    until(&mut c, "the blur", |_| watch.said(1, "focus false"));
    let before = typed(&watch);
    c.event(Event::Text("b".into()), 0);
    std::thread::sleep(Duration::from_millis(100));
    c.receive_activity(0);
    assert_eq!(typed(&watch), before);
    // Enter on the slot's stop gives the keyboard back without a press:
    // the page takes the focus at once, its frame with it, and hears the
    // next key.
    let focused = |w: &setup::Watch| w.lines(1).iter().filter(|l| *l == "focus true").count();
    let once = focused(&watch);
    c.shell.media_focus = Some(Control::Slot);
    c.event(Event::Key(Key::Enter), 0);
    assert!(c.shell.stage.slot.keys);
    assert!(session(&c).body.focused());
    until(&mut c, "the focus after Enter", |_| focused(&watch) > once);
    until(&mut c, "the frame's focus", |_| entered(&watch) == 2);
    c.event(Event::Text("c".into()), 0);
    until(&mut c, "a key after Enter", |_| {
        watch.said(1, "key Up 67 99 0")
    });
    // Escape gives the keyboard back to the stage and the page lets go.
    c.event(Event::Key(Key::Escape), 0);
    assert!(!c.shell.stage.slot.keys);
    assert!(!session(&c).body.focused());
    drop(c);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_hidden_page_keeps_its_picture_and_wakes_the_app_only_to_load() {
    let dir = folder("hidden");
    let (mut c, woken) = scene(1280, 760, Some(Setup::fake(Fake::Normal, &dir, WAIT)));
    // Behind another screen from the start, it runs all the same.
    c.gallery(vec![("/a.png".into(), "a".into())], "/a.png");
    let (handle, _rx, _calls) = Handle::page_fixture("room-1", PAGE, "Tablica");
    own(&mut c, handle, page(0));
    assert_eq!(c.activity_mode(), None);
    c.one_mut().unwrap().body.volume(0.0);
    let watch = setup(&c).watch.clone();
    let start = Instant::now();
    let ready = |c: &ChatScene| {
        let runs = setup(c).watch.runs.lock().unwrap().len();
        runs > 0 && shared(c).status().ready
    };
    while watch.frames.load(Ordering::SeqCst) < 2 || !ready(&c) || woken.load(Ordering::SeqCst) == 0
    {
        assert!(start.elapsed() < WAIT, "waited for the hidden page");
        std::thread::sleep(Duration::from_millis(5));
    }
    // Every frame was taken; the app was woken only for the load, and the
    // page then hears the volume it was given meanwhile.
    assert_eq!(woken.load(Ordering::SeqCst), 1);
    assert!(!c.receive_activity(0));
    until(&mut c, "the volume", |_| {
        pushed(&watch, 1, &[r#""volume":0.0"#])
    });
    let first = picture_size(FIRST.0, FIRST.1, 1.0);
    assert_eq!(*watch.size.lock().unwrap(), (first.0, first.1));
    // Shown again, it draws the picture it has at once.
    c.images.gallery = None;
    c.sync_body();
    assert!(c.receive_activity(0));
    let area = content(&c);
    let s = shot(&c, "page-shown-again");
    assert_eq!(pixel(&s, 1280, (area.x + 1, area.y + 1)), band((1, 1)));
    // Hidden in the background, it stops asking to be drawn.
    loaded(&mut c);
    let restore = target(&c, window::Target::Restore).unwrap();
    click(&mut c, restore);
    let hide = target(&c, window::Target::Minimize).unwrap();
    click(&mut c, hide);
    assert_eq!(c.activity_mode(), Some(Mode::Hidden));
    std::thread::sleep(Duration::from_millis(50));
    assert!(!c.receive_activity(0));
    shot(&c, "page-hidden");
    drop(c);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_crashed_page_offers_a_reload_that_brings_it_back() {
    let dir = folder("crash");
    let (mut c, _) = scene(1280, 760, Some(Setup::fake(Fake::Crash, &dir, WAIT)));
    let (handle, mut rx, _calls) = Handle::page_fixture("room-1", PAGE, "Tablica");
    own(&mut c, handle, page(0));
    until(&mut c, "the failure", |c| {
        matches!(session(c).state(c.activity.clock), Some(Err(_)))
    });
    let retry = target(&c, window::Target::Retry).expect("a reload");
    shot(&c, "page-crashed");
    *setup(&c).fake.as_ref().unwrap().lock().unwrap() = Fake::Normal;
    click(&mut c, retry);
    assert!(matches!(rx.try_recv(), Ok(Input::Reload)));
    assert_eq!(session(&c).state(c.activity.clock), Some(Ok(())));
    // The room loads it again under a new number.
    deliver(&mut c, View::Update("room-1".into(), playing(page(1))));
    loaded(&mut c);
    assert_eq!(setup(&c).watch.starts.load(Ordering::SeqCst), 2);
    drop(c);
    let _ = std::fs::remove_dir_all(&dir);
}

/// In a call with your own page running, and the call's started after it,
/// which the stand-in runs as `second`.
fn two(dir: &Path, second: Fake, [mine, theirs]: [Handle; 2]) -> ChatScene {
    let patience = Duration::from_secs(2);
    let (mut c, _) = scene(1280, 760, Some(Setup::fake(Fake::Normal, dir, patience)));
    in_call(&mut c);
    let mine = View::Playing(PERSONAL.into(), mine, playing(page(0)));
    deliver(&mut c, mine);
    c.sync_body();
    until(&mut c, "your own page", |c| runs(c, Side::Own));
    *setup(&c).fake.as_ref().unwrap().lock().unwrap() = second;
    let theirs = View::Playing(CALL.into(), theirs.seated(), playing(page(0)));
    deliver(&mut c, theirs);
    c.sync_body();
    c
}

/// The page on a side is there and nothing failed.
fn runs(c: &ChatScene, side: Side) -> bool {
    let s = c.activity.sessions.on(side);
    s.is_some_and(|s| s.state(c.activity.clock).is_none())
}

/// The page of a start still does what it is told.
fn answers(c: &mut ChatScene, start: usize) {
    let watch = setup(c).watch.clone();
    let run = watch.runs.lock().unwrap()[start - 1].clone();
    let text = "ping".into();
    let _ = run.tx.send(pump::Msg::Send(ToHelper::Commit { text }));
    until(c, "an answer", |_| watch.said(start, "commit ping"));
}

#[test]
fn a_page_that_fails_beside_another_is_reloaded_alone() {
    let failed = |c: &ChatScene, side| {
        let s = c.activity.sessions.on(side).unwrap();
        matches!(s.state(c.activity.clock), Some(Err(_)))
    };
    // One that never starts, and one that goes away right after.
    for second in [Fake::Silent, Fake::Crash] {
        let dir = folder(&format!("beside-{second:?}"));
        let (mine, mut own, _own_calls) = Handle::page_fixture("room-1", PAGE, "Tablica");
        let (theirs, mut call, _calls) = Handle::page_fixture("room-2", PAGE, "Orbita");
        let mut c = two(&dir, second, [mine, theirs.seated()]);
        until(&mut c, "the failure", |c| failed(c, Side::Call));
        assert!(runs(&c, Side::Own));
        answers(&mut c, 1);
        shot(&c, &format!("beside-{second:?}").to_lowercase());
        *setup(&c).fake.as_ref().unwrap().lock().unwrap() = Fake::Normal;
        c.fire_on(Side::Call, window::Target::Retry);
        assert!(matches!(call.try_recv(), Ok(Input::Reload)));
        deliver(&mut c, View::Update("room-2".into(), playing(page(1))));
        until(&mut c, "the call's page", |c| runs(c, Side::Call));
        // Your own ran all the while, and goes the same way without the
        // call's noticing.
        assert!(own.try_recv().is_err());
        let started = setup(&c).watch.runs.lock().unwrap().clone();
        assert_eq!(started.len(), 3);
        let first = &started[0];
        let _ = first.tx.send(pump::Msg::Send(ToHelper::Close));
        until(&mut c, "your own to fail", |c| failed(c, Side::Own));
        assert!(runs(&c, Side::Call));
        answers(&mut c, 3);
        drop(c);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn a_page_out_of_sight_leaves_the_other_the_whole_frame() {
    let dir = folder("sight");
    let (mine, _own, _own_calls) = Handle::page_fixture("room-1", PAGE, "Tablica");
    let (theirs, _call, _calls) = Handle::page_fixture("room-2", PAGE, "Orbita");
    let mut c = two(&dir, Fake::Normal, [mine, theirs.seated()]);
    c.resize(1920, 1080);
    c.rescale(2.);
    c.stage_visibility(false, 2.);
    // The pixels of both pictures, none before a page has started, and how
    // many a side's comes to where it may have at most so many.
    let both = |c: &ChatScene| {
        let runs = setup(c).watch.runs.lock().unwrap().clone();
        let pixels = |run: &Arc<Shared>| {
            let p = run.picture.lock().unwrap();
            f64::from(p.width) * f64::from(p.height)
        };
        [0, 1].map(|i| runs.get(i).map_or(0., pixels))
    };
    let within = |c: &ChatScene, side, most| {
        let area = c.parts_on(side).unwrap().page();
        let (w, h, _) = placed_size(area, 2., most);
        f64::from(w) * f64::from(h)
    };
    let alone = |c: &ChatScene| within(c, Side::Own, AREA);
    // Just these: a smaller picture may be one from before.
    let halves = |c: &ChatScene| both(c) == Side::BOTH.map(|side| within(c, side, AREA / 2.));
    let drawn = |c: &ChatScene| {
        let call = c.activity.sessions.on(Side::Call).unwrap();
        call.placed.unwrap().2
    };
    let place = |c: &mut ChatScene, frame: Rect| {
        c.activity.sessions.on_mut(Side::Own).unwrap().frame = frame;
        c.sync_body();
    };
    // Large enough to ask for more than half of a frame, beside a stage that
    // asks for all of one.
    let half = Rect::new(900, 120, 900, 640);
    place(&mut c, half);
    until(&mut c, "a part for each", |c| halves(c));
    assert!(drawn(&c) && both(&c)[0] < alone(&c));
    // Over all of the stage's page, and in full screen.
    let whole = c.window_area();
    place(&mut c, whole);
    assert!(!drawn(&c));
    until(&mut c, "all of it", |c| both(c)[0] == alone(c));
    place(&mut c, half);
    until(&mut c, "a part again", |c| halves(c));
    assert!(drawn(&c));
    c.fire_on(Side::Own, window::Target::Full);
    c.sync_body();
    assert!(!drawn(&c));
    until(&mut c, "the whole screen", |c| both(c)[0] == alone(c));
    drop(c);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn both_pages_close_with_the_app_in_the_time_of_one() {
    let dir = folder("both-close");
    let (mine, _own, _own_calls) = Handle::page_fixture("room-1", PAGE, "Tablica");
    let (theirs, _call, _calls) = Handle::page_fixture("room-2", PAGE, "Orbita");
    let mut c = two(&dir, Fake::Normal, [mine, theirs.seated()]);
    until(&mut c, "the call's page", |c| runs(c, Side::Call));
    let watch = setup(&c).watch.clone();
    c.stop_activities(WAIT);
    // Neither has only what the other left of the time, and both are gone.
    assert_eq!(*watch.stops.lock().unwrap(), [WAIT, WAIT]);
    assert_eq!(profiles(&dir), 0);
    drop(c);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_scene_gone_with_a_panic_gives_its_page_little_time_to_close() {
    for panicking in [false, true] {
        let dir = folder(if panicking { "panicked" } else { "dropped" });
        let (mut c, _) = scene(1280, 760, Some(Setup::fake(Fake::Normal, &dir, WAIT)));
        let (handle, _rx, _calls) = Handle::page_fixture("room-1", PAGE, "Tablica");
        own(&mut c, handle, page(0));
        loaded(&mut c);
        let watch = setup(&c).watch.clone();
        if panicking {
            // The window's thread fails with the scene on its stack.
            let unwound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
                let _scene = c;
                panic!("a fault in the window's thread");
            }));
            assert!(unwound.is_err());
        } else {
            drop(c);
        }
        let deadline = Instant::now() + WAIT;
        while watch.stops.lock().unwrap().is_empty() {
            assert!(Instant::now() < deadline, "the page was not stopped");
            std::thread::sleep(Duration::from_millis(20));
        }
        let given = if panicking {
            pump::ON_PANIC
        } else {
            pump::ON_DROP
        };
        assert_eq!(*watch.stops.lock().unwrap(), [given]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn a_helper_that_never_says_hello_fails_within_its_patience() {
    let dir = folder("silent");
    let patience = Duration::from_millis(300);
    let (mut c, woken) = scene(1280, 760, Some(Setup::fake(Fake::Silent, &dir, patience)));
    let (handle, _rx, _calls) = Handle::page_fixture("room-1", PAGE, "Tablica");
    let start = Instant::now();
    own(&mut c, handle, page(0));
    until(&mut c, "the failure", |c| {
        session(c).body.trouble().is_some()
    });
    // The wait for the hello ran out, and nothing else ended the start. How
    // long the machine took for the rest says nothing about the app.
    let refused = setup(&c).watch.refused.lock().unwrap().clone();
    assert_eq!(refused, [std::io::ErrorKind::TimedOut]);
    assert!(start.elapsed() >= patience);
    assert!(woken.load(Ordering::SeqCst) > 0);
    assert!(matches!(session(&c).state(0), Some(Err(_))));
    assert!(target(&c, window::Target::Retry).is_some());
    let area = content(&c);
    let s = c.one_mut().unwrap();
    s.body.tab(area, false);
    assert!(!s.body.focused());
    drop(c);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn without_the_engine_a_page_says_so_and_the_quiz_still_runs() {
    let (mut c, woken) = scene(1280, 760, None);
    let card = Entry {
        install: PAGE.into(),
        name: "Tablica".into(),
        version: "1.0.0".into(),
        description: "Rysujcie razem.".into(),
        running: false,
        supported: true,
        devices: None,
        seats: Some(8),
        min_players: Some(1),
        categories: None,
        author: None,
        permissions: vec![],
        solo: true,
        artwork: Default::default(),
    };
    let reason = language::worker_message(Support::Page.reason());
    assert_eq!(c.unsupported(&card), Some(reason));
    let (handle, _rx, _calls) = Handle::page_fixture("room-1", PAGE, "Tablica");
    own(&mut c, handle, page(0));
    // A plain line, with no reload to offer.
    assert_eq!(session(&c).state(0), None);
    assert!(target(&c, window::Target::Retry).is_none());
    let area = content(&c);
    assert_eq!(
        session(&c).body.reading(area),
        vec![(area, reason.to_string())]
    );
    assert!(session(&c).body.stops(area).is_empty());
    shot(&c, "page-not-installed");
    assert_eq!(woken.load(Ordering::SeqCst), 0);
    // The quiz runs as before.
    let (quiz, _quiz_rx) = Handle::fixture("room-2", QUIZ, "Orbita");
    let board = Board {
        prompt: "Ile planet ma Układ Słoneczny?".into(),
        choices: vec!["7".into(), "8".into(), "9".into()],
        total: 5,
        ..Board::default()
    };
    let state = Box::new(State {
        presence: Presence::default(),
        content: Content::Quiz(board),
        phase: Phase::Ready,
    });
    deliver(&mut c, View::Playing(PERSONAL.into(), quiz, state));
    assert_eq!(session(&c).body.stops(content(&c)).len(), 3);
    // With the engine found, a page card runs.
    let dir = folder("installed");
    c.activity.pages.setup = Some(Arc::new(Setup::fake(Fake::Normal, &dir, WAIT)));
    assert_eq!(c.unsupported(&card), None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_reload_starts_the_page_again() {
    let dir = folder("reload");
    let (mut c, _) = scene(1280, 760, Some(Setup::fake(Fake::Normal, &dir, WAIT)));
    let (handle, mut rx, mut calls) = Handle::page_fixture("room-1", PAGE, "Tablica");
    own(&mut c, handle, page(0));
    loaded(&mut c);
    let watch = setup(&c).watch.clone();
    let mut first = None;
    until(&mut c, "the first call", |_| {
        first = calls.try_next();
        first.is_some()
    });
    let (_, stale) = first.unwrap();
    // The reload from the activity's settings.
    let settings = target(&c, window::Target::Settings).unwrap();
    click(&mut c, settings);
    let reload = target(&c, window::Target::Reload).unwrap();
    click(&mut c, reload);
    assert!(matches!(rx.try_recv(), Ok(Input::Reload)));
    assert_eq!(session(&c).state(c.activity.clock), Some(Ok(())));
    // The room answers with its next load; the page starts again with it.
    let started = Instant::now();
    deliver(&mut c, View::Update("room-1".into(), playing(page(1))));
    loaded(&mut c);
    let took = started.elapsed();
    assert_eq!(watch.starts.load(Ordering::SeqCst), 2);
    until(&mut c, "the second call", |_| calls.try_next().is_some());
    // An answer the old page never got does not reach the new one.
    stale(true, r#"{"late":1}"#.into());
    std::thread::sleep(Duration::from_millis(100));
    c.receive_activity(0);
    assert!(!watch.said(2, r#"reply true {"late":1}"#));
    eprintln!("REPORT stand-in reload {} ms", took.as_millis());
    drop(c);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_engine_is_told_which_pointers_the_computer_has() {
    let told = |mouse, touch| {
        let told = setup::pointers(mouse, touch);
        let numbers = told.split(['=', ',']).filter_map(|n| n.parse::<u32>().ok());
        numbers.collect::<Vec<_>>()
    };
    // All pointers, the main one, the same for hovering, and the fingers.
    assert_eq!(told(true, false), [4, 4, 2, 2, 0]);
    assert_eq!(told(true, true), [6, 4, 2, 2, 10]);
    assert_eq!(told(false, true), [2, 2, 1, 1, 10]);
    assert_eq!(told(false, false), told(true, false));
}

/// The press that opened an activity was in the app, where the engine does
/// not see it: a browser would count it for the page.
#[test]
fn an_activity_may_play_before_anybody_pressed_anything_in_it() {
    let dir = folder("autoplay");
    let (mut c, _) = scene(1280, 760, Some(Setup::fake(Fake::Normal, &dir, WAIT)));
    let (handle, _rx, _calls) = Handle::page_fixture("room-1", PAGE, "Tablica");
    own(&mut c, handle, page(0));
    loaded(&mut c);
    let switches = setup(&c).watch.switches.lock().unwrap()[0].clone();
    let plays = "autoplay-policy=no-user-gesture-required";
    assert!(switches.iter().any(|s| s == plays), "{switches:?}");
    drop(c);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Composited on the processor, the engine leaves out the whole frame of an
/// activity that draws with WebGPU, and the person saw black. Linux has
/// WebGPU only with Vulkan, and without it WebGL needs the switch.
#[test]
fn the_engine_composites_an_activity_where_it_can_draw_it() {
    let dir = folder("composited");
    let setup = Setup::fake(Fake::Normal, &dir, WAIT);
    let on_processor = |player| {
        let open = Open {
            player,
            ..Default::default()
        };
        let switches = setup.switches_for(&open);
        switches.iter().any(|s| s == "disable-gpu-compositing")
    };
    let linux = cfg!(target_os = "linux");
    assert_eq!([false, true].map(on_processor), [linux, true]);
    let vulkan = |player| setup::composites(player, true);
    let activity = linux.then_some("enable-features=Vulkan");
    assert_eq!(vulkan(false), activity);
    assert_eq!(vulkan(true), Some("disable-gpu-compositing"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_log_has_what_went_wrong_in_a_page_and_nothing_of_anybodys() {
    let dir = folder("told");
    let (mut c, _) = scene(1280, 760, Some(Setup::fake(Fake::Normal, &dir, WAIT)));
    let (handle, _rx, _calls) = Handle::page_fixture("room-1", PAGE, "planted title");
    own(&mut c, handle, page(0));
    loaded(&mut c);
    let watch = setup(&c).watch.clone();
    let run = shared(&c);
    let say = |text: &str| {
        let text = format!("fake:{text}");
        let _ = run.tx.send(pump::Msg::Send(ToHelper::Commit { text }));
    };
    say("trouble planted");
    say("crash");
    until(&mut c, "the end", |c| session(c).body.trouble().is_some());
    drop(c);
    let start = Instant::now();
    let told = loop {
        let told = watch.told.lock().unwrap().clone();
        if told.last().is_some_and(|line| line.ends_with(": closed")) {
            break told;
        }
        assert!(start.elapsed() < WAIT, "{told:?}");
        std::thread::sleep(Duration::from_millis(5));
    };
    assert!(
        told.iter().all(|line| !line.contains("planted")),
        "{told:?}"
    );
    let name = told[0].strip_suffix(": opens").unwrap();
    assert!(name.starts_with("activity "));
    let told: Vec<&str> = told
        .iter()
        .map(|line| line.strip_prefix(name).unwrap().trim_start_matches(": "))
        .filter(|line| !line.starts_with("sound "))
        .collect();
    assert_eq!(
        told,
        [
            "opens",
            "the page loaded, 200",
            "uncaught TypeError in another host/….js:7",
            "googlevideo.com/videoplayback answered 403",
            "the process of a frame ended: another host/…",
            "video 1 in another host/… failed: PipelineStatus 3 (decoding)",
            "the provider's player could not play it, 5",
            "the helper ended by itself, without a code",
            "closed",
        ]
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_page_gives_the_engine_the_pinned_key_of_its_own_instance_alone() {
    let dir = folder("pinned");
    let mut engine = Setup::fake(Fake::Normal, &dir, WAIT);
    // Two instances the person pinned and one an authority vouches for.
    engine.pinned = Arc::new(|origin: &str| match origin {
        "https://chat.test" => Some("Y2hhdC50ZXN0".to_owned()),
        "https://other.test" => Some("b3RoZXIudGVzdA==".to_owned()),
        _ => None,
    });
    let (mut c, _) = scene(1280, 760, Some(engine));
    let (handle, _rx, _calls) = Handle::page_fixture("room-1", PAGE, "Tablica");
    own(&mut c, handle, page(0));
    loaded(&mut c);
    let vouched = Page {
        src: "https://vouched.test/_stellarr/activities/launch/key/index.html".into(),
        cookie: None,
        origin: "https://vouched.test".into(),
        ..page(1)
    };
    deliver(&mut c, View::Update("room-1".into(), playing(vouched)));
    until(&mut c, "the second start", |c| {
        setup(c).watch.switches.lock().unwrap().len() == 2
    });
    let keys: Vec<Vec<String>> = setup(&c)
        .watch
        .switches
        .lock()
        .unwrap()
        .iter()
        .map(|start| {
            start
                .iter()
                .filter(|s| s.starts_with("ignore-certificate-errors-spki-list"))
                .cloned()
                .collect()
        })
        .collect();
    assert_eq!(
        keys,
        [
            vec!["ignore-certificate-errors-spki-list=Y2hhdC50ZXN0".to_owned()],
            vec![],
        ]
    );
    drop(c);
    let _ = std::fs::remove_dir_all(&dir);
}
