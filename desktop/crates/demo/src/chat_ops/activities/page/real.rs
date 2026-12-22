//! The real engine behind a page, through the app's own session code:
//! Orbita on a call's stage, in the room column and in full screen, a
//! reload, the microphone's level a page asks for, and what the picture
//! path costs. Needs the helper built in the target folder (or
//! `STELLARR_ENGINE_HELPER`), the engine pack in `STELLARR_ENGINE_DIR`,
//! `STELLARR_API_BIN` and `sqlite3`; Linux only, since it reads `/proc`.
//! Shots go to `STELLARR_ACTIVITY_PPM`; numbers go to stderr as `REPORT`.
#[path = "../../../../../engine-helper/tests/support/instance.rs"]
mod instance;

use super::tests::{
    CALL, click, content, deliver, folder, in_call, own, playing, scene, session, setup, shared,
    shot, target, until_for,
};
use super::*;
use instance::{Instance, Launch, ORIGIN};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use stellarr_client::chat_ops::activities::{Calls, View};

/// The colour of Orbita's answer buttons.
const OPTION: [u8; 3] = [0x39, 0x31, 0x5b];
const START: Duration = Duration::from_secs(45);

/// A setup for the helper in the target folder and the engine pack, with
/// the app's engine switches and those for the instance's front. The
/// front's certificate is self-signed: the engine takes it as it takes one
/// the person pinned, by the key the app reads from the certificate itself.
fn engine(dir: &Path, instance: &Instance) -> Setup {
    let helper = std::env::var_os("STELLARR_ENGINE_HELPER")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            // The helper sits in the profile's folder, above the test.
            let exe = std::env::current_exe().unwrap();
            let mut found = exe.ancestors().map(|d| d.join("stellarr-engine-helper"));
            found.find(|p| p.is_file()).expect("the helper, built")
        });
    let pack = std::env::var_os("STELLARR_ENGINE_DIR").expect("STELLARR_ENGINE_DIR");
    let mut setup = Setup::testing(helper, pack.into(), dir, Duration::from_secs(30));
    // The app's own switches, and more for the machine at hand, as the
    // helper's own tests take them: `STELLARR_ENGINE_SWITCHES`, separated
    // by `;`.
    let mut switches = setup::engine_switches();
    let more = std::env::var("STELLARR_ENGINE_SWITCHES").unwrap_or_default();
    switches.extend(more.split(';').filter(|s| !s.is_empty()).map(String::from));
    let accept = "ignore-certificate-errors-spki-list=";
    switches.extend(
        instance
            .switches()
            .into_iter()
            .filter(|s| !s.starts_with(accept)),
    );
    setup.switches(switches);
    let key = stellarr_client::trust::engine_key(&instance.front.certificate);
    assert_eq!(key.as_deref(), Some(instance.front.spki.as_str()));
    setup.pinned = Arc::new(move |origin: &str| key.clone().filter(|_| origin == ORIGIN));
    setup.log = Some(dir.join("helper.log"));
    setup
}

/// The profiles of the helpers that run in `dir`.
fn profiles(dir: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(dir.join("runtime")) else {
        return 0;
    };
    let profile = |e: &std::fs::DirEntry| e.file_name().to_string_lossy().starts_with("profile-");
    entries.flatten().filter(profile).count()
}

fn examples() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/activities")
}

/// A copy of a package whose description declares no native kind, so it
/// is an HTML package that runs as a page.
fn as_page(from: &Path, dir: &Path) -> PathBuf {
    let to = dir.join(from.file_name().unwrap());
    std::fs::create_dir_all(&to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap();
        if name == "stellarr.json" {
            let text = std::fs::read_to_string(&path).unwrap();
            let rest = text.split_once("[native:").map(|(head, tail)| {
                let (_, after) = tail.split_once("] ").unwrap();
                format!("{head}{after}")
            });
            std::fs::write(to.join(name), rest.unwrap_or(text)).unwrap();
        } else {
            std::fs::copy(&path, to.join(name)).unwrap();
        }
    }
    to
}

fn page_of(launch: &Launch, load: u32) -> Page {
    Page {
        src: launch.src.clone(),
        origin: ORIGIN.into(),
        permissions: launch.permissions.clone(),
        embed_hosts: vec![],
        load,
        files: false,
        gifs: false,
        giphy: false,
    }
}

/// Answers the page's calls as the room task would.
fn answer(instance: &Instance, launch: &Launch, calls: &mut Calls) {
    while let Some((body, reply)) = calls.try_next() {
        let (ok, body) = instance.relay(launch, &body);
        reply(ok, body)
    }
}

/// Where a colour is in the page's picture.
fn find(c: &ChatScene, rgb: [u8; 3]) -> Option<(u32, u32)> {
    let shared = shared(c);
    let p = shared.picture.lock().unwrap();
    let at = p
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .position(|px| px[..3] == rgb)? as u32;
    Some((at % p.width.max(1), at / p.width.max(1)))
}

/// Whether a drawn surface shows a colour inside `r`.
fn shows(s: &Surface, r: Rect, rgb: [u8; 3]) -> bool {
    let w = s.width() as usize;
    (r.y..r.y + r.height as i32).any(|y| {
        (r.x..r.x + r.width as i32).any(|x| {
            let i = 4 * (y as usize * w + x as usize);
            s.pixels()[i..i + 3] == rgb
        })
    })
}

/// The end of the helper's own output.
fn helper_log(dir: &Path) -> String {
    let text = std::fs::read_to_string(dir.join("helper.log")).unwrap_or_default();
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(40)..].join("\n")
}

#[test]
#[ignore = "needs the helper, the engine pack, STELLARR_API_BIN and sqlite3"]
fn orbita_runs_as_a_page_on_the_stage_in_the_room_and_in_full_screen() {
    let instance = Instance::start();
    let dir = folder("orbita");
    let install = instance.install(&as_page(&examples().join("orbita"), &dir), "orbita");
    let launch = instance.launch(&install);
    let (mut c, _) = scene(1280, 760, Some(engine(&dir, &instance)));
    let watch = setup(&c).watch.clone();

    // A call's page, on the call's stage.
    in_call(&mut c);
    let (handle, _rx, mut calls) = Handle::page_fixture("room-1", &install, "Orbita");
    let created = Instant::now();
    deliver(
        &mut c,
        View::Playing(CALL.into(), handle, playing(page_of(&launch, 0))),
    );
    assert_eq!(c.activity_mode(), Some(Mode::Stage));
    until_for(&mut c, "Orbita's answers", START, |c| {
        answer(&instance, &launch, &mut calls);
        assert!(session(c).body.trouble().is_none(), "{}", helper_log(&dir));
        session(c).state(0).is_none() && find(c, OPTION).is_some()
    });
    let first = watch.first.lock().unwrap().unwrap() - created;
    eprintln!(
        "REPORT orbita first picture {} ms, answers drawn {} ms after the body was made",
        first.as_millis(),
        created.elapsed().as_millis()
    );
    let area = content(&c);
    until_for(&mut c, "a picture of the stage's part", START, |c| {
        answer(&instance, &launch, &mut calls);
        *watch.size.lock().unwrap() == (area.width, area.height) && find(c, OPTION).is_some()
    });
    let s = shot(&c, "orbita-stage");
    assert!(shows(&s, area, OPTION), "the stage shows no answers");

    // Your own page, in the room column; the call's is left for it.
    let (handle, mut rx, mut calls) = Handle::page_fixture("room-2", &install, "Orbita");
    let created = Instant::now();
    own(&mut c, handle, page_of(&launch, 0));
    assert_eq!(c.activity_mode(), Some(Mode::Room));
    let area = content(&c);
    until_for(&mut c, "a picture of the room column", START, |c| {
        answer(&instance, &launch, &mut calls);
        assert!(session(c).body.trouble().is_none(), "{}", helper_log(&dir));
        let size = *watch.size.lock().unwrap() == (area.width, area.height);
        session(c).state(0).is_none() && size && find(c, OPTION).is_some()
    });
    eprintln!(
        "REPORT orbita in the room: answers drawn {} ms after the body was made",
        created.elapsed().as_millis()
    );
    let s = shot(&c, "orbita-room");
    assert!(shows(&s, area, OPTION), "the room shows no answers");

    // Full screen: the whole window, the dock up a moment.
    let full = target(&c, window::Target::Full).unwrap();
    click(&mut c, full);
    assert_eq!(c.activity_mode(), Some(Mode::Full));
    until_for(&mut c, "a picture of the window", START, |c| {
        answer(&instance, &launch, &mut calls);
        *watch.size.lock().unwrap() == (1280, 760) && find(c, OPTION).is_some()
    });
    let s = shot(&c, "orbita-full");
    assert!(
        shows(&s, Rect::new(0, 0, 1280, 760), OPTION),
        "full screen shows no answers"
    );
    c.event(Event::Key(Key::Escape), 0);

    // A reload starts the helper again with the room's next load.
    let settings = target(&c, window::Target::Settings).unwrap();
    click(&mut c, settings);
    let reload = target(&c, window::Target::Reload).unwrap();
    let asked = Instant::now();
    click(&mut c, reload);
    assert!(matches!(rx.try_recv(), Ok(Input::Reload)));
    deliver(
        &mut c,
        View::Update("room-2".into(), playing(page_of(&launch, 1))),
    );
    until_for(&mut c, "the reloaded page", START, |c| {
        answer(&instance, &launch, &mut calls);
        session(c).state(0).is_none()
    });
    let loaded = asked.elapsed();
    let drawn = {
        let mut drawn = None;
        let end = Instant::now() + START;
        while Instant::now() < end {
            c.receive_activity(0);
            answer(&instance, &launch, &mut calls);
            if find(&c, OPTION).is_some() {
                drawn = Some(asked.elapsed());
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        drawn
    };
    eprintln!(
        "REPORT orbita reload: page loaded {} ms, answers drawn {} after the reload was asked",
        loaded.as_millis(),
        drawn.map_or("never".into(), |d| format!("{} ms", d.as_millis()))
    );
    assert_eq!(watch.starts.load(Ordering::SeqCst), 3);
    shot(&c, "orbita-reloaded");
    drop(c);
    let end = Instant::now() + Duration::from_secs(10);
    while profiles(&dir) > 0 {
        assert!(Instant::now() < end, "profiles left behind");
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "needs the helper, the engine pack, STELLARR_API_BIN and sqlite3"]
fn a_self_signed_instance_shows_its_page_only_with_the_key_of_its_pin() {
    let instance = Instance::start();
    let dir = folder("pinned");
    let install = instance.install(&as_page(&examples().join("orbita"), &dir), "orbita");
    let launch = instance.launch(&install);
    // No key until the person's pin has let the front's certificate through.
    let let_through = Arc::new(AtomicBool::new(false));
    let mut helper = engine(&dir, &instance);
    let key = (helper.pinned)(ORIGIN);
    let pin = let_through.clone();
    helper.pinned = Arc::new(move |origin: &str| {
        key.clone()
            .filter(|_| origin == ORIGIN && pin.load(Ordering::SeqCst))
    });
    let (mut c, _) = scene(1280, 760, Some(helper));
    let watch = setup(&c).watch.clone();
    let (handle, _rx, mut calls) = Handle::page_fixture("room-1", &install, "Orbita");
    own(&mut c, handle, page_of(&launch, 0));
    until_for(&mut c, "the host page", START, |_| {
        answer(&instance, &launch, &mut calls);
        watch.frames.load(Ordering::SeqCst) > 0
    });
    // The engine refuses the certificate, so the activity's frame stays
    // empty: Orbita answers within a third of a second when it loads.
    let end = Instant::now() + Duration::from_secs(5);
    while Instant::now() < end {
        c.receive_activity(0);
        answer(&instance, &launch, &mut calls);
        assert!(find(&c, OPTION).is_none(), "Orbita drawn without the key");
        std::thread::sleep(Duration::from_millis(20));
    }
    // With the key, the page's next start loads it.
    let_through.store(true, Ordering::SeqCst);
    deliver(
        &mut c,
        View::Update("room-1".into(), playing(page_of(&launch, 1))),
    );
    until_for(&mut c, "Orbita's answers", START, |c| {
        answer(&instance, &launch, &mut calls);
        assert!(session(c).body.trouble().is_none(), "{}", helper_log(&dir));
        watch.starts.load(Ordering::SeqCst) == 2 && find(c, OPTION).is_some()
    });
    let switches = watch.switches.lock().unwrap().clone();
    let accepts = |start: &Vec<String>| {
        start
            .iter()
            .any(|s| s.starts_with("ignore-certificate-errors-spki-list="))
    };
    assert_eq!(
        switches.iter().map(accepts).collect::<Vec<_>>(),
        [false, true]
    );
    drop(c);
    let end = Instant::now() + Duration::from_secs(10);
    while profiles(&dir) > 0 {
        assert!(Instant::now() < end, "profiles left behind");
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "needs the helper, the engine pack and STELLARR_API_BIN"]
fn the_microphones_level_reaches_a_page_the_person_lets_hear_it() {
    let instance = Instance::start();
    let dir = folder("media");
    let package = Path::new(env!("CARGO_MANIFEST_DIR")).join("../engine-helper/tests/media");
    let install = instance.install_with(&package, "media", &instance::sdk());
    let launch = instance.launch(&install);
    let (mut c, _) = scene(1280, 760, Some(engine(&dir, &instance)));
    let watch = setup(&c).watch.clone();
    in_call(&mut c);
    let (handle, _rx, mut calls) = Handle::page_fixture("room-1", &install, "Media");
    let page = View::Playing(CALL.into(), handle, playing(page_of(&launch, 0)));
    deliver(&mut c, page);
    // The page's own words, each once in the order it says them.
    let mut read = 0;
    let mut hears = |c: &mut ChatScene, line: &str| {
        until_for(c, line, START, |_| {
            answer(&instance, &launch, &mut calls);
            let lines = watch.lines(1);
            let Some(at) = lines[read..].iter().position(|l| l == line) else {
                return false;
            };
            read += at + 1;
            true
        })
    };
    hears(&mut c, r#"media ready ["cameraTile","microphoneLevel"]"#);
    let area = content(&c);
    // The page says so before it is drawn, and a press on a page nobody sees
    // yet is lost.
    until_for(&mut c, "the page's picture", START, |c| {
        let got = super::tests::pixel(&shot(c, "media-page"), 1280, (area.x + 5, area.y + 5));
        got == [0x20, 0x20, 0x3a]
    });
    let button = |x: i32| Rect::new(area.x + x, area.y + 40, 1, 1);
    let asks = |c: &mut ChatScene| {
        click(c, button(70));
        until_for(c, "the question", START, |c| c.consent_open());
    };
    // Enter keeps to the harmless answer.
    asks(&mut c);
    shot(&c, "media-consent");
    c.event(Event::Key(Key::Enter), 0);
    hears(
        &mut c,
        r#"media refused ["microphoneLevel","Permission denied."]"#,
    );
    asks(&mut c);
    let allow = c.activity_question_card().unwrap().yes.unwrap();
    click(&mut c, allow);
    hears(&mut c, r#"media open "microphoneLevel""#);
    // What the call's microphone hears, and nothing of it while muted.
    let meter = c.voice.as_mut().unwrap().activity_level(true).unwrap();
    let speak = |c: &mut ChatScene, muted: bool| {
        let v = c.voice.as_mut().unwrap();
        if v.muted != muted {
            v.mute();
        }
    };
    speak(&mut c, false);
    let on = Arc::new(AtomicBool::new(true));
    let voice = std::thread::spawn({
        let on = on.clone();
        move || {
            while on.load(Ordering::SeqCst) {
                meter.hear(0.5);
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    });
    hears(&mut c, "media level 0.5");
    speak(&mut c, true);
    hears(&mut c, "media level 0");
    speak(&mut c, false);
    hears(&mut c, "media level 0.5");
    shot(&c, "media-level");
    // Stopped with the button beside the activity's tools.
    let stop = window::Target::Stop(Device::MicrophoneLevel);
    let at = target(&c, stop).expect("its Stop");
    click(&mut c, at);
    hears(&mut c, r#"media ended ["microphoneLevel","stopped"]"#);
    assert!(target(&c, stop).is_none());
    on.store(false, Ordering::SeqCst);
    voice.join().unwrap();
    // Your camera, in the place the page has for it: asked for, and shown
    // once the call has a picture of it.
    let mut hears = |c: &mut ChatScene, line: &str| {
        until_for(c, line, START, |_| {
            answer(&instance, &launch, &mut calls);
            watch.lines(1).iter().any(|l| l == line)
        })
    };
    click(&mut c, button(670));
    hears(&mut c, "media tiles 3");
    let wanted = |c: &ChatScene| c.voice.as_ref().unwrap().wanted_cameras().unwrap();
    until_for(&mut c, "whose cameras it shows", START, |c| {
        wanted(c).watching == ["ola"]
    });
    click(&mut c, button(190));
    until_for(&mut c, "the question", START, |c| c.consent_open());
    let allow = c.activity_question_card().unwrap().yes.unwrap();
    click(&mut c, allow);
    until_for(&mut c, "the camera", START, |c| wanted(c).sending);
    let picture = |color| crate::shell::fixture_picture(320, 240, |s| s.clear(color));
    wanted(&c).showcase.filmed(picture(rgb(200, 180, 60)));
    wanted(&c).showcase.show("ola", picture(rgb(40, 170, 90)));
    hears(&mut c, r#"media open "cameraTile""#);
    let shows = |c: &ChatScene, (x, y): (i32, i32), want: [u8; 3]| {
        let got = super::tests::pixel(&shot(c, "media-camera"), 1280, (area.x + x, area.y + y));
        got.iter().zip(want).all(|(a, b)| a.abs_diff(b) < 8)
    };
    until_for(&mut c, "both pictures", START, |c| {
        shows(c, (140, 200), [40, 170, 90]) && shows(c, (140, 340), [200, 180, 60])
    });
    // Beside them the page is as it was.
    assert!(shows(&c, (30, 200), [0x30, 0x30, 0x58]));
    let stop = window::Target::Stop(Device::CameraTile);
    let at = target(&c, stop).expect("its Stop");
    click(&mut c, at);
    hears(&mut c, r#"media ended ["cameraTile","stopped"]"#);
    assert!(!wanted(&c).sending && shows(&c, (140, 340), [0x30, 0x30, 0x58]));
    // Neither device itself is ever the page's. A computer without one says
    // so instead; the engine's own test has devices to refuse.
    click(&mut c, button(550));
    let raw = || {
        let mut lines = watch.lines(1);
        lines.retain(|l| l.starts_with("media raw "));
        lines
    };
    until_for(&mut c, "both devices", START, |_| {
        answer(&instance, &launch, &mut calls);
        raw().len() == 2
    });
    assert!(!raw().iter().any(|l| l.contains("granted")), "{:?}", raw());
    drop(c);
    let end = Instant::now() + Duration::from_secs(10);
    while profiles(&dir) > 0 {
        assert!(Instant::now() < end, "profiles left behind");
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The keyboard given without a press reaches the page inside the host
/// page: with Enter on the stage's stop, given before the page loaded, and
/// by a screen reader.
#[test]
#[ignore = "needs the helper, the engine pack and STELLARR_API_BIN"]
fn enter_and_a_screen_reader_give_a_page_the_keyboard() {
    let instance = Instance::start();
    let package = Path::new(env!("CARGO_MANIFEST_DIR")).join("../engine-helper/tests/input");
    let install = instance.install(&package, "input");
    for (way, reader) in [("enter", false), ("early", false), ("reader", true)] {
        let dir = folder(way);
        let launch = instance.launch(&install);
        let (mut c, _) = scene(1280, 760, Some(engine(&dir, &instance)));
        let watch = setup(&c).watch.clone();
        in_call(&mut c);
        let (handle, _rx, mut calls) = Handle::page_fixture("room-1", &install, "Input");
        let page = View::Playing(CALL.into(), handle, playing(page_of(&launch, 0)));
        deliver(&mut c, page);
        assert_eq!(c.activity_mode(), Some(Mode::Stage));
        let give = |c: &mut ChatScene| {
            if reader {
                let tree = crate::accessibility::Snapshot::new(1., None, Some(&*c));
                let inside = |i: &&crate::accessibility::Item| {
                    i.node.role() == accesskit::Role::Button && i.node.label() == Some("Input")
                };
                // The stage's own stop, before it, has the same name.
                let item = tree.items.iter().rfind(inside).expect("the page's stop");
                assert!(item.focus(None, Some(c)));
            } else {
                c.shell.media_focus = Some(Control::Slot);
                c.event(Event::Key(Key::Enter), 0);
            }
            assert!(c.shell.stage.slot.keys && session(c).body.focused());
        };
        if way == "early" {
            assert!(session(&c).state(0).is_some(), "still loading");
            give(&mut c);
        }
        until_for(&mut c, "the page's picture", START, |c| {
            answer(&instance, &launch, &mut calls);
            session(c).state(0).is_none() && find(c, [0x33, 0x44, 0x55]).is_some()
        });
        let mut hears = |c: &mut ChatScene, start: &str| {
            until_for(c, start, START, |_| {
                answer(&instance, &launch, &mut calls);
                watch.lines(1).iter().any(|l| l.starts_with(start))
            })
        };
        if way != "early" {
            give(&mut c)
        }
        // The page is drawn before it has loaded, which is when a keyboard
        // given early comes to it.
        hears(&mut c, r#"input focused "page""#);
        c.event(Event::Text("w".into()), 0);
        hears(&mut c, r#"input keydown ["w""#);
        hears(&mut c, r#"input keyup ["w""#);
        drop(c);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// User plus system CPU time of a process, in clock ticks.
fn ticks(pid: &str) -> u64 {
    let text = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
    let Some(close) = text.rfind(')') else {
        return 0;
    };
    let fields: Vec<&str> = text[close + 2..].split(' ').collect();
    let field = |i: usize| {
        fields
            .get(i)
            .and_then(|f| f.parse::<u64>().ok())
            .unwrap_or(0)
    };
    field(11) + field(12)
}

/// A process and everything below it.
fn family(root: u32) -> Vec<u32> {
    let parents: Vec<(u32, u32)> = std::fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let pid = e.file_name().to_string_lossy().parse::<u32>().ok()?;
            let text = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
            let rest = &text[text.rfind(')')? + 2..];
            Some((pid, rest.split(' ').nth(1)?.parse().ok()?))
        })
        .collect();
    let mut members = vec![root];
    let mut i = 0;
    while i < members.len() {
        let parent = members[i];
        members.extend(
            parents
                .iter()
                .filter(|(_, p)| *p == parent)
                .map(|(c, _)| *c),
        );
        i += 1;
    }
    members
}

/// Proportional memory of a process, in kB.
fn pss(pid: u32) -> u64 {
    std::fs::read_to_string(format!("/proc/{pid}/smaps_rollup"))
        .unwrap_or_default()
        .lines()
        .find_map(|l| {
            l.strip_prefix("Pss:")?
                .trim()
                .strip_suffix("kB")?
                .trim()
                .parse()
                .ok()
        })
        .unwrap_or(0)
}

fn spread(mut values: Vec<f64>) -> (f64, f64) {
    if values.is_empty() {
        return (0.0, 0.0);
    }
    values.sort_unstable_by(f64::total_cmp);
    let average = values.iter().sum::<f64>() / values.len() as f64;
    let p95 = values[(values.len() * 95).div_ceil(100) - 1];
    (average, p95)
}

#[test]
#[ignore = "a measurement; needs the helper, the engine pack, STELLARR_API_BIN and sqlite3"]
fn a_page_that_repaints_every_frame_costs_this_much() {
    let instance = Instance::start();
    let dir = folder("motion");
    let motion = Path::new(env!("CARGO_MANIFEST_DIR")).join("../engine-helper/tests/motion");
    let install = instance.install(&motion, "motion");
    let launch = instance.launch(&install);
    let (w, h) = (1280, 720);
    let (mut c, _) = scene(w, h, Some(engine(&dir, &instance)));
    let (handle, _rx, mut calls) = Handle::page_fixture("room-1", &install, "Motion");
    let created = Instant::now();
    own(&mut c, handle, page_of(&launch, 0));
    let full = target(&c, window::Target::Full).unwrap();
    click(&mut c, full);
    let watch = setup(&c).watch.clone();
    until_for(&mut c, "the motion page", START, |c| {
        answer(&instance, &launch, &mut calls);
        let drawn = watch.frames.load(Ordering::SeqCst) > 0;
        session(c).state(0).is_none() && watch.said(1, "motion ready") && drawn
    });
    let first = watch.first.lock().unwrap().unwrap() - created;
    until_for(&mut c, "a picture of the window", START, |_| {
        *watch.size.lock().unwrap() == (w, h)
    });
    // A press in the left third repaints the whole page every frame.
    for _ in 0..5 {
        click(&mut c, Rect::new(w as i32 / 6, h as i32 / 2, 1, 1));
        let end = Instant::now() + Duration::from_secs(2);
        while !watch.said(1, "motion full") && Instant::now() < end {
            c.receive_activity(0);
            std::thread::sleep(Duration::from_millis(20));
        }
        if watch.said(1, "motion full") {
            break;
        }
    }
    assert!(
        watch.said(1, "motion full"),
        "the page did not start moving"
    );
    std::thread::sleep(Duration::from_secs(1));
    // Every picture taken, and the scene recorded once for each, for ten
    // seconds, as the app's loop would.
    let mut recorder = Surface::recorder(w, h);
    let frames = watch.frames.load(Ordering::SeqCst);
    let takes = watch.takes.lock().unwrap().len();
    let cpu = ticks("self");
    let start = Instant::now();
    let mut paints = vec![];
    let mut drawn = frames;
    // The page's colour changes every frame: a picture whose middle keeps
    // its colour came from the engine without the page's newer frames.
    let middle = |c: &ChatScene| {
        let shared = shared(c);
        let p = shared.picture.lock().unwrap();
        let i = 4 * ((p.height / 2) * p.width + p.width / 2) as usize;
        p.rgba.get(i..i + 3).map(|px| [px[0], px[1], px[2]])
    };
    let mut colour = middle(&c);
    let mut changes = 0;
    while start.elapsed() < Duration::from_secs(10) {
        let now = watch.frames.load(Ordering::SeqCst);
        if now == drawn {
            std::thread::sleep(Duration::from_millis(1));
            continue;
        }
        drawn = now;
        let painted = Instant::now();
        c.receive_activity(0);
        recorder.reset();
        c.draw(&mut recorder);
        paints.push(painted.elapsed().as_secs_f64() * 1000.0);
        let now = middle(&c);
        if now != colour {
            changes += 1;
            colour = now;
        }
    }
    let seconds = start.elapsed().as_secs_f64();
    // Clock ticks are hundredths of a second: ticks a second are percent.
    let cpu = (ticks("self") - cpu) as f64 / seconds;
    let received = watch.frames.load(Ordering::SeqCst) - frames;
    let took: Vec<f64> = watch.takes.lock().unwrap()[takes..]
        .iter()
        .map(|d| d.as_secs_f64() * 1000.0)
        .collect();
    let (take, take_95) = spread(took);
    let (paint, paint_95) = spread(paints.clone());
    let root = *watch.pid.lock().unwrap();
    let helper: u64 = family(root.expect("a helper process"))
        .into_iter()
        .map(pss)
        .sum();
    eprintln!(
        "REPORT motion {w}x{h} full repaint: {:.1} frames/s received, {} scenes recorded in {seconds:.1} s, {:.1} new colours/s",
        received as f64 / seconds,
        paints.len(),
        changes as f64 / seconds
    );
    let nudges = watch
        .lines(1)
        .iter()
        .filter(|l| l.ends_with("view resized there and back"))
        .count();
    eprintln!("REPORT motion view nudged {nudges} times after its pictures stopped");
    eprintln!("REPORT motion app CPU {cpu:.1}% of one core (this process, helper excluded)");
    eprintln!(
        "REPORT motion per frame: take avg {take:.2} ms p95 {take_95:.2} ms (pump thread); scene record avg {paint:.2} ms p95 {paint_95:.2} ms (UI thread); together avg {:.2} ms",
        take + paint
    );
    eprintln!(
        "REPORT motion helper PSS {} MB over its processes",
        helper / 1024
    );
    eprintln!(
        "REPORT motion first picture {} ms after the body was made",
        first.as_millis()
    );
    // A page that repaints every frame and is heard at less than half the
    // engine's rate stalled somewhere: say where it was.
    if received.min(changes) as f64 / seconds < 30.0 {
        let console = watch.console.lock().unwrap().clone();
        panic!(
            "the page stalled at {received} frames, {changes} new colours in {seconds:.1} s\nconsole: {console:?}\nhelper:\n{}",
            helper_log(&dir)
        );
    }
    assert!(helper > 0);
    drop(c);
    // The helper closes on its own thread; its profile goes last.
    let end = Instant::now() + Duration::from_secs(10);
    while profiles(&dir) > 0 {
        assert!(Instant::now() < end, "profiles left behind");
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "a measurement"]
fn the_picture_path_per_frame() {
    use stellarr_engine::fake::Mode as Fake;
    use stellarr_engine::{Engine, FromHelper};
    let dir = folder("path");
    for (bw, bh) in [(1920u32, 1080u32), (3840, 2160)] {
        let (pw, ph, k) = picture_size(bw, bh, 1.0);
        let config = stellarr_engine::Config {
            helper: dir.join("none"),
            engine: dir.join("none"),
            profile: dir.join("profile"),
            runtime: dir.clone(),
            max_width: setup::MOST,
            max_height: setup::MOST,
            sandbox: stellarr_engine::Sandbox::Off,
            switches: vec![],
            log: None,
            patience: Duration::from_secs(5),
        };
        let (engine, events) = Engine::spawn_fake(&config, Fake::Normal, None).unwrap();
        let mut picture = stellarr_engine::Picture::default();
        let mut recorder = Surface::recorder(bw, bh);
        let (mut takes, mut records) = (vec![], vec![]);
        for i in 0..40u32 {
            // Each new size repaints the whole picture.
            let height = ph - i % 2;
            engine
                .send(&stellarr_engine::ToHelper::Resize {
                    width: pw,
                    height,
                    scale: k,
                })
                .unwrap();
            let (slot, width, height, dirty) = loop {
                match events.recv_timeout(Duration::from_secs(5)).unwrap() {
                    FromHelper::Frame {
                        slot,
                        width,
                        height,
                        dirty,
                    } => break (slot, width, height, dirty),
                    _ => continue,
                }
            };
            let start = Instant::now();
            picture.take(&engine, slot, width, height, dirty).unwrap();
            takes.push(start.elapsed().as_secs_f64() * 1000.0);
            let start = Instant::now();
            recorder.reset();
            let drawn = recorder.bitmap(
                Rect::new(0, 0, bw, bh),
                picture.width,
                picture.height,
                &picture.rgba,
                false,
            );
            records.push(start.elapsed().as_secs_f64() * 1000.0);
            assert!(drawn, "the picture fits the frame's budget");
        }
        let (take, take_95) = spread(takes);
        let (record, record_95) = spread(records);
        eprintln!(
            "REPORT path box {bw}x{bh} -> picture {pw}x{ph} at scale {k:.3}: take avg {take:.2} ms p95 {take_95:.2} ms, bitmap record avg {record:.2} ms p95 {record_95:.2} ms, {:.1} MB a frame",
            f64::from(pw * ph * 4) / 1e6
        );
        engine.close(Duration::from_secs(2));
    }
    let _ = std::fs::remove_dir_all(&dir);
}
