//! A video provider's player in the real engine: what the provider learns,
//! what the player can reach, what comes of a press in it, and what the app
//! hears for its log. The provider is a server of the test's own. Needs the
//! engine pack, and for a player inside an activity `STELLARR_API_BIN`.

mod support;

use std::path::Path;
use std::time::Duration;
use stellarr_engine::wire::{Key, KeyKind};
use stellarr_engine::{FromHelper, Media, Open, ToHelper};
use support::instance::{Instance, sdk};
use support::provider::{ORIGIN, PLAYER, Provider};
use support::{APP_SANDBOX, Run, native, place};

const PATIENCE: Duration = Duration::from_secs(30);
/// The ground every page of these tests paints.
const GROUND: [u8; 3] = [0x20, 0x50, 0x80];

fn start<'a>(name: &str, provider: &Provider, near: bool) -> Run<'a> {
    let run = Run::start(name, APP_SANDBOX, &provider.switches(near)).unwrap();
    size(&run, 640, 360);
    run.send(ToHelper::Open(Open {
        origin: ORIGIN.into(),
        src: PLAYER.into(),
        title: "A film".into(),
        locale: "pl".into(),
        volume: 1.0,
        player: true,
        ..Default::default()
    }));
    run
}

fn size(run: &Run, width: u32, height: u32) {
    run.send(ToHelper::Resize {
        width,
        height,
        scale: 1.0,
    });
}

/// A page on the ground's colour that runs `script`; it says things to the
/// test through its console.
fn page(body: &str, script: &str) -> String {
    format!(
        "<!doctype html><style>html,body{{margin:0;height:100%;background:#205080}}</style>{body}\
         <script>const say = (...a) => console.log('film', ...a);{script}</script>"
    )
}

fn said(run: &mut Run, wanted: &str) -> bool {
    run.hears(
        PATIENCE,
        |e| matches!(e, FromHelper::Console { text, .. } if text == wanted),
    )
}

/// Every line the page said that starts with `about`.
fn lines(run: &Run, about: &str) -> Vec<String> {
    let start = format!("film {about}");
    run.said
        .iter()
        .filter_map(|e| match e {
            FromHelper::Console { text, .. } if text.starts_with(&start) => Some(text.clone()),
            _ => None,
        })
        .collect()
}

#[test]
#[ignore = "needs the engine pack"]
fn a_player_starts_by_itself_and_its_provider_learns_the_instance_alone() {
    let provider = Provider::start(&page(
        "",
        "say('kept', localStorage.getItem('a'), document.cookie || 'none');
         localStorage.setItem('a', '1');
         document.cookie = 'a=1; Secure; SameSite=None';
         const sound = new AudioContext(), tone = sound.createOscillator();
         tone.connect(sound.destination); tone.start();
         say('ready');",
    ));
    // Twice: what the first run stored went with it.
    for _ in 0..2 {
        let mut run = start("player-learns", &provider, false);
        assert!(
            run.shows(GROUND, PATIENCE).is_some(),
            "{:?}\n{}",
            run.said,
            run.engine_log()
        );
        assert!(said(&mut run, "film ready"), "{:?}", run.said);
        assert_eq!(lines(&run, "kept"), ["film kept null none"]);
        // It plays with its sound before anyone pressed anything in it.
        assert!(
            run.hears(PATIENCE, |e| matches!(e, FromHelper::Audio { samples, .. }
                if samples.iter().any(|s| s.abs() > 0.1))),
            "{:?}",
            run.said
        );
        run.send(ToHelper::Close);
        run.wait(support::CLOSE, |e| *e == FromHelper::Closed);
    }
    let seen = provider.seen();
    let films: Vec<_> = seen.iter().filter(|s| s.host == "player.test").collect();
    assert!(films.len() >= 2, "{seen:?}");
    let film = films[0];
    assert_eq!(film.path, "/embed/film?autoplay=1");
    assert_eq!(film.header("referer"), Some("https://chat.test/"));
    assert_eq!(film.header("cookie"), None);
    let language = film.header("accept-language").unwrap_or_default();
    assert!(language.starts_with("pl"), "{language}");
    assert!(seen.iter().all(|s| s.host != "chat.test"), "{seen:?}");
}

#[test]
#[ignore = "needs the engine pack"]
fn a_player_reaches_the_internet_and_nothing_in_the_persons_network() {
    let film = page(
        "",
        "const ask = (what, url) => fetch(url, { cache: 'no-store' })
             .then(() => say(what, 'came'), () => say(what, 'refused'));
         const load = (what, tag, url) => new Promise((done) => {
             const at = document.createElement(tag);
             at.onload = () => done(say(what, 'came'));
             at.onerror = () => done(say(what, 'refused'));
             setTimeout(() => done(), 3000);
             at.src = url;
             document.body.append(at);
         });
         const socket = (what, url) => new Promise((done) => {
             const at = new WebSocket(url);
             at.onopen = () => done(say(what, 'came'));
             at.onerror = () => done(say(what, 'refused'));
         });
         const call = async () => {
             const rtc = new RTCPeerConnection({ iceServers: [{ urls: 'stun:127.0.0.1:UDP' }] });
             rtc.createDataChannel('a');
             await rtc.setLocalDescription();
             await new Promise((done) => setTimeout(done, 3000));
         };
         (async () => {
             await ask('elsewhere', 'https://cdn.test/video');
             await ask('number', 'https://127.0.0.1:NEAR/number');
             await ask('name', 'https://near.test/name');
             await ask('number-behind', 'https://cdn.test/to-a-number');
             await ask('name-behind', 'https://cdn.test/to-a-name');
             await load('picture', 'img', 'https://near.test/picture');
             await load('frame', 'iframe', 'https://near.test/frame');
             await socket('socket', 'wss://near.test/socket');
             await call();
             say('done');
         })();",
    );
    let provider = Provider::start(&film);
    let mut run = start("player-reaches", &provider, false);
    assert!(said(&mut run, "film done"), "{:?}", run.said);
    eprintln!("{:?}", run.said);
    assert_eq!(lines(&run, "elsewhere"), ["film elsewhere came"]);
    for what in [
        "number ",
        "name ",
        "number-behind",
        "name-behind",
        "picture",
        "socket",
    ] {
        let said = lines(&run, what);
        assert!(said.iter().all(|s| s.ends_with("refused")), "{said:?}");
        assert!(!said.is_empty(), "{what}");
    }
    assert!(provider.near().is_empty(), "{:?}", provider.near());
    assert_eq!(provider.datagrams(), 0);

    // A provider's own name that leads there is no better.
    let provider = Provider::start(&film);
    let mut run = start("player-near", &provider, true);
    assert!(
        run.hears(
            PATIENCE,
            |e| matches!(e, FromHelper::Failed { url, .. } if url == PLAYER)
        ),
        "{:?}",
        run.said
    );
    assert!(provider.seen().is_empty(), "{:?}", provider.seen());
}

/// `play(file)` says whether the page may, and `tone(seconds)` is a file.
const SOUND: &str = "
    const play = (file) => new Audio(URL.createObjectURL(file)).play()
        .then(() => say('plays'), (e) => say('refused', e.name));
    const tone = (seconds) => {
        const rate = 8000, count = rate * seconds;
        const at = new DataView(new ArrayBuffer(44 + 2 * count));
        const words = (from, text) => [...text].forEach((c, i) => at.setUint8(from + i, c.charCodeAt(0)));
        words(0, 'RIFF'); at.setUint32(4, 36 + 2 * count, true); words(8, 'WAVEfmt ');
        at.setUint32(16, 16, true); at.setUint16(20, 1, true); at.setUint16(22, 1, true);
        at.setUint32(24, rate, true); at.setUint32(28, 2 * rate, true);
        at.setUint16(32, 2, true); at.setUint16(34, 16, true);
        words(36, 'data'); at.setUint32(40, 2 * count, true);
        for (let i = 0; i < count; i++) at.setInt16(44 + 2 * i, 8000 * Math.sin(i / 3), true);
        return new Blob([at.buffer], { type: 'audio/wav' });
    };";

#[test]
#[ignore = "needs the engine pack"]
fn the_app_hears_what_became_of_a_players_sound_its_requests_and_its_process() {
    let provider = Provider::start(&page(
        "",
        &format!(
            "{SOUND}
             (async () => {{
                 await fetch('/gone?sig=planted');
                 await play(tone(1));
                 await play(new Blob(['planted'], {{ type: 'audio/wav' }}));
                 window.worker = new Worker(URL.createObjectURL(new Blob(['postMessage(0)'])));
                 await new Promise((come) => worker.onmessage = come);
                 say('ready');
             }})();"
        ),
    ));
    let mut run = start("player-told", &provider, false);
    assert!(said(&mut run, "film ready"));
    let mut media = |wanted: &dyn Fn(&Media) -> bool| {
        let heard = run.hears(PATIENCE, |e| match e {
            FromHelper::Media { url, event, .. } => {
                assert!(url.starts_with("https://player.test/embed/film"), "{url}");
                assert!(!url.contains('?'), "{url}");
                wanted(event)
            }
            _ => false,
        });
        // Its sound is among what it said, and is left out.
        assert!(
            heard,
            "{:?}",
            run.said.iter().filter(told).collect::<Vec<_>>()
        );
    };
    media(&|event| *event == Media::Plays);
    media(&|event| *event == Media::Fed);
    media(&|event| *event == Media::Ended);
    media(&|event| match event {
        Media::Failed(why) => why[0].0 == "PipelineStatus" && (12..=14).contains(&why[0].1),
        _ => false,
    });
    let missed = |e: &FromHelper| match e {
        FromHelper::Missed { url, status, code } => Some((url.clone(), *status, *code)),
        _ => None,
    };
    let missed: Vec<_> = run.said.iter().filter_map(missed).collect();
    let gone = "https://player.test/gone".to_owned();
    assert!(missed.contains(&(gone, 404, 0)), "{missed:?}");
    let words = format!("{:?}", run.said.iter().filter(told).collect::<Vec<_>>());
    assert!(!words.contains("planted"), "{words}");
    // The player's frame has a process of its own, which is the one with a
    // worker: the page around it has none, and a spare process no page.
    #[cfg(target_os = "linux")]
    {
        let helper = run.engine.pid().unwrap();
        let works = |pid: &u32| {
            support::threads(*pid)
                .iter()
                .any(|t| t == "DedicatedWorker")
        };
        let family = support::family(helper);
        let players: Vec<u32> = family.iter().map(|p| p.pid).filter(works).collect();
        assert_eq!(players.len(), 1, "{family:?}");
        let killed = std::process::Command::new("kill")
            .args(["-9", &players[0].to_string()])
            .status();
        assert!(killed.unwrap().success());
        let film = "https://player.test/embed/film";
        let heard = run.hears(
            PATIENCE,
            |e| matches!(e, FromHelper::Lost { url } if url == film),
        );
        let words: Vec<_> = run.said.iter().filter(told).collect();
        assert!(heard, "{players:?} of {family:?}: {words:?}");
        let crashed = |e: &FromHelper| matches!(e, FromHelper::Crashed { .. });
        assert!(!run.said.iter().any(crashed), "the page around it went too");
    }
}

/// What a helper says for the app's log alone.
fn told(message: &&FromHelper) -> bool {
    matches!(
        message,
        FromHelper::Missed { .. }
            | FromHelper::Media { .. }
            | FromHelper::Lost { .. }
            | FromHelper::Unplayable { .. }
    )
}

/// A provider's player inside an activity, where nobody pressed anything: it
/// plays with the app's switch alone, since the engine never saw the press in
/// the app that opened the activity. And the number it gives its page for not
/// playing reaches the app.
#[test]
#[ignore = "needs the engine pack and STELLARR_API_BIN"]
fn a_player_in_an_activity_starts_by_itself_and_the_app_hears_why_it_does_not() {
    let instance = Instance::start();
    let package = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/embed");
    let launch = instance.launch(&instance.install_with(&package, "embed", &sdk()));
    let provider = Provider::start(&page(
        "",
        &format!(
            "{SOUND}
             const tell = (event, info) => parent.postMessage(
                 JSON.stringify({{ event, info, id: 'planted', channel: 'widget' }}), '*');
             tell('infoDelivery', {{ currentTime: 1 }});
             tell('onError', 150);
             play(tone(1)).then(() => say('ready'));"
        ),
    ));
    let host = "www.youtube.com";
    let (rule, spki) = provider.at(host);
    let mut switches = instance.switches();
    switches[0] = switches[0].replace("MAP * ", &format!("{rule},MAP * "));
    switches[1] = format!("{},{spki}", switches[1]);
    let free = "autoplay-policy=no-user-gesture-required".to_owned();
    for (more, wanted) in [
        (None, "film refused NotAllowedError"),
        (Some(free), "film plays"),
    ] {
        let mut switches = switches.clone();
        switches.extend(more);
        let mut run = Run::start("activity-embed", APP_SANDBOX, &switches).unwrap();
        let (instance, launch) = (&instance, &launch);
        run.relay = Some(Box::new(move |body| instance.relay(launch, body)));
        size(&run, 640, 360);
        run.send(ToHelper::Open(Open {
            origin: ORIGIN.into(),
            src: launch.src.clone(),
            title: "Embed".into(),
            embed_hosts: vec![host.into()],
            locale: "pl".into(),
            volume: 1.0,
            ..Default::default()
        }));
        assert!(said(&mut run, "film ready"), "{:?}", run.said);
        assert!(said(&mut run, wanted), "{wanted}: {:?}", run.said);
        let why = FromHelper::Unplayable { code: 150 };
        assert!(run.hears(PATIENCE, |e| *e == why), "{:?}", run.said);
        run.send(ToHelper::Close);
        run.wait(support::CLOSE, |e| *e == FromHelper::Closed);
    }
}

/// Whether Windows lists a video of the engine's as what keeps the display
/// on, which it tells an administrator alone.
#[cfg(windows)]
fn keeps_the_display_on() -> bool {
    let out = std::process::Command::new("powercfg")
        .arg("/requests")
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let said = String::from_utf8_lossy(&out.stdout);
    let display = said.split("SYSTEM:").next().unwrap_or_default();
    display.contains("Video Wake Lock")
}

/// Whether macOS lists such a video among what keeps the display on.
#[cfg(target_os = "macos")]
fn keeps_the_display_on() -> bool {
    let out = std::process::Command::new("pmset")
        .args(["-g", "assertions"])
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&out.stdout);
    said.lines()
        .any(|line| line.contains("DisplaySleep") && line.contains("Video Wake Lock"))
}

/// The engine keeps the display on for a video that plays in a page, and
/// lets go of it while the app's window does not show.
#[test]
#[ignore = "needs the engine pack"]
fn a_film_keeps_the_display_on_while_the_window_shows() {
    let provider = Provider::start(&page(
        "<canvas width=64 height=36 hidden></canvas><video muted></video>",
        "const at = document.querySelector('canvas'), draw = at.getContext('2d');
         setInterval(() => { draw.fillStyle = `hsl(${Date.now() % 360} 90% 50%)`; draw.fillRect(0, 0, 64, 36); }, 50);
         const film = document.querySelector('video');
         film.onplaying = () => say('plays');
         film.srcObject = at.captureStream(20);
         film.play();
         document.onvisibilitychange = () => say('is', document.visibilityState);",
    ));
    let mut run = start("player-seen", &provider, false);
    assert!(said(&mut run, "film plays"), "{:?}", run.said);
    #[cfg(any(windows, target_os = "macos"))]
    let held = |run: &mut Run, wanted: bool| {
        let end = std::time::Instant::now() + Duration::from_secs(10);
        while keeps_the_display_on() != wanted {
            assert!(std::time::Instant::now() < end, "wanted {wanted}");
            run.idle(Duration::from_millis(200));
        }
    };
    #[cfg(not(any(windows, target_os = "macos")))]
    let held = |_: &mut Run, _: bool| {};
    held(&mut run, true);
    run.send(ToHelper::Seen(false));
    assert!(said(&mut run, "film is hidden"), "{:?}", run.said);
    held(&mut run, false);
    run.send(ToHelper::Seen(true));
    assert!(said(&mut run, "film is visible"), "{:?}", run.said);
    held(&mut run, true);
    // It paints again without being asked to.
    let painted = run.wait(PATIENCE, |e| matches!(e, FromHelper::Frame { .. }));
    assert!(painted.is_some());
}

#[test]
#[ignore = "needs the engine pack"]
fn a_player_opens_a_pressed_link_and_goes_nowhere_itself() {
    let provider = Provider::start(&page(
        "<a href='https://watch.test/film?t=1' target='_blank' style='position:fixed;inset:0 50% 50% 0'></a>
         <a href='http://watch.test/plain' target='_blank' style='position:fixed;inset:0 0 50% 50%'></a>
         <a href='https://192.168.1.1/' target='_blank' style='position:fixed;inset:50% 0 0 50%'></a>
         <a href='https://watch.test/away' style='position:fixed;inset:50% 50% 0 0'></a>",
        "window.open('https://watch.test/unasked');
         try { top.location = 'https://watch.test/top'; } catch { say('top refused'); }
         setTimeout(() => say('ready'), 1000);",
    ));
    let mut run = start("player-links", &provider, false);
    assert!(said(&mut run, "film ready"), "{:?}", run.said);
    assert!(
        run.shows(GROUND, PATIENCE).is_some(),
        "the player stayed: {:?}",
        run.said
    );
    run.click(500, 90);
    run.click(500, 270);
    run.click(100, 90);
    let popups = |run: &Run| {
        let popup = |e: &FromHelper| match e {
            FromHelper::Popup { url } => Some(url.clone()),
            _ => None,
        };
        run.said.iter().filter_map(popup).collect::<Vec<_>>()
    };
    assert!(
        run.hears(PATIENCE, |e| matches!(e, FromHelper::Popup { .. })),
        "{:?}",
        run.said
    );
    run.idle(Duration::from_secs(1));
    assert_eq!(popups(&run), ["https://watch.test/film?t=1"]);
    // One that leaves its provider is lost, and the app hears of it.
    run.click(100, 270);
    assert!(
        run.hears(
            PATIENCE,
            |e| matches!(e, FromHelper::Failed { url, .. } if url == PLAYER)
        ),
        "{:?}",
        run.said
    );
    let seen = provider.seen();
    assert!(seen.iter().all(|s| s.host != "watch.test"), "{seen:?}");
}

#[test]
#[ignore = "needs the engine pack"]
fn a_player_gets_the_keys_and_the_screen_and_no_device_file_or_notice() {
    let provider = Provider::start(&page(
        "<button style='position:fixed;inset:0;opacity:0'></button>",
        "window.onfocus = () => say('focused');
         document.onkeydown = (e) => say('key', e.key);
         document.onfullscreenchange = () => say('full', !!document.fullscreenElement);
         const told = (what, ask) => Promise.resolve().then(ask).then(
             (answer) => say(what, answer === 'denied' ? 'refused' : 'given'), () => say(what, 'refused'));
         (async () => {
             await told('microphone', () => navigator.mediaDevices.getUserMedia({ audio: true }));
             await told('camera', () => navigator.mediaDevices.getUserMedia({ video: true }));
             await told('screen', () => navigator.mediaDevices.getDisplayMedia());
             await told('notices', () => Notification.requestPermission());
             await told('clipboard', () => navigator.clipboard.readText());
             say('ready');
         })();
         const press = [
             () => document.documentElement.requestFullscreen(),
             () => {
                 const link = document.createElement('a');
                 link.download = 'film.txt';
                 link.href = URL.createObjectURL(new Blob(['film']));
                 link.click();
             },
             () => {
                 const field = document.createElement('input');
                 field.type = 'file';
                 field.click();
             },
         ];
         document.querySelector('button').onclick = () => press.shift()?.();",
    ));
    let mut run = start("player-asks", &provider, false);
    assert!(said(&mut run, "film ready"), "{:?}", run.said);
    for what in ["microphone", "camera", "screen", "notices", "clipboard"] {
        assert_eq!(lines(&run, what), [format!("film {what} refused")]);
    }
    assert!(run.shows(GROUND, PATIENCE).is_some());

    // The keys go to the player itself, though nothing in it was pressed.
    run.send(ToHelper::Focus(true));
    assert!(said(&mut run, "film focused"), "{:?}", run.said);
    for kind in [KeyKind::Down, KeyKind::Char, KeyKind::Up] {
        run.send(ToHelper::Key(Key {
            kind,
            code: 0x4d,
            native: native(place::M),
            character: 'm' as u16,
            unmodified: 'm' as u16,
            modifiers: 0,
        }));
    }
    assert!(said(&mut run, "film key m"), "{:?}", run.said);

    run.click(320, 180);
    // The app gives it the window and takes that back, as it asks.
    assert!(run.hears(PATIENCE, |e| *e == FromHelper::Fullscreen(true)));
    size(&run, 1280, 720);
    assert!(said(&mut run, "film full true"), "{:?}", run.said);
    run.send(ToHelper::LeaveFullscreen);
    size(&run, 640, 360);
    assert!(said(&mut run, "film full false"), "{:?}", run.said);

    run.click(320, 180);
    // Its sandbox stops a download before the helper is asked.
    assert!(
        run.hears(PATIENCE, |e| matches!(e, FromHelper::Console { text, .. }
            if text.starts_with("Download is disallowed"))),
        "{:?}",
        run.said
    );
    run.click(320, 180);
    assert!(
        run.hears(PATIENCE, |e| matches!(e, FromHelper::Refused { what, .. }
        if what == "file dialog"))
    );
    run.idle(Duration::from_secs(1));
    let saved = |e: &FromHelper| {
        matches!(
            e,
            FromHelper::Download { .. } | FromHelper::Downloaded { .. }
        )
    };
    assert!(!run.said.iter().any(saved), "{:?}", run.said);
}

#[test]
#[ignore = "needs the engine pack"]
fn the_app_hears_what_a_player_copies_where_the_engine_does_not_reach_the_systems_clipboard() {
    let provider = Provider::start(&page(
        "<button style='position:fixed;inset:0;opacity:0'></button><textarea style='position:fixed;top:-99px'></textarea>",
        "const field = document.querySelector('textarea');
         const press = [
             () => {
                 field.value = 'https://watch.test/film';
                 field.select();
                 say('copied', document.execCommand('copy'));
             },
             () => location.reload(),
         ];
         document.querySelector('button').onclick = () => press.shift()();
         say('ready', typeof __stellarrHelper);",
    ));
    let mut run = start("player-copies", &provider, false);
    let copies = FromHelper::Clipboard {
        text: "https://watch.test/film".into(),
    };
    let done = |e: &FromHelper| matches!(e, FromHelper::Console { text, .. } if text == "film copied true");
    // Again in the document that takes the first one's place.
    for _ in 0..2 {
        assert!(said(&mut run, "film ready undefined"), "{:?}", run.said);
        assert!(run.shows(GROUND, PATIENCE).is_some());
        run.said.clear();
        // A press before the new document is drawn goes nowhere.
        let pressed = (0..8).any(|_| {
            run.click(320, 180);
            run.hears(Duration::from_secs(3), done)
        });
        assert!(pressed, "{:?}", run.said);
        run.idle(Duration::from_secs(1));
        assert_eq!(run.said.contains(&copies), cfg!(target_os = "linux"));
        run.click(320, 180);
    }
}
