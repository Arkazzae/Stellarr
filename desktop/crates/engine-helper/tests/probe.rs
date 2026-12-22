//! What reaches an activity through the engine and what comes back: input,
//! text and composition, cursors, sound, pointer lock, full screen,
//! downloads, the clipboard, popups, codecs, the bridge seen from the frame,
//! the session's dock, shared files and GIFs answered by the app, input at
//! device scale 2 and focus leaving the page. The probe package
//! (`tests/probe`) logs each finding to the console as `probe <what> <json>`;
//! the test drives it and prints a report. Needs the engine pack and
//! `STELLARR_API_BIN`.
#![cfg(any(target_os = "linux", windows))]

mod support;

use serde_json::{Value, json};
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};
use stellarr_engine::wire::{Button, Key, KeyKind, Pointer, modifiers};
use stellarr_engine::{FromHelper, Open, ToHelper};
use support::instance::{Instance, ORIGIN};
use support::{APP_SANDBOX, Place, Run, native, place};

/// The background of the page's `#pad`.
const PAD: [u8; 3] = [0x33, 0x44, 0x55];
/// How long anything the page does at once may take on a slow machine.
const SOON: Duration = Duration::from_secs(10);

/// Findings the probe logged, in order: `(what, json)`.
fn findings(run: &Run) -> Vec<(String, String)> {
    run.said
        .iter()
        .filter_map(|e| match e {
            FromHelper::Console { text, .. } => {
                let rest = text.strip_prefix("probe ")?;
                let (what, value) = rest.split_once(' ').unwrap_or((rest, ""));
                // "fullscreen exit" and similar keep their second word.
                Some((what.to_owned(), value.trim().to_owned()))
            }
            _ => None,
        })
        .collect()
}

fn finding(run: &Run, what: &str) -> Option<String> {
    findings(run)
        .into_iter()
        .rev()
        .find(|(w, _)| w == what)
        .map(|(_, v)| v)
}

/// Waits until the probe logged `what`.
fn expect(run: &mut Run, what: &str, patience: Duration) -> Option<String> {
    let end = Instant::now() + patience;
    loop {
        if let Some(value) = finding(run, what) {
            return Some(value);
        }
        if Instant::now() > end {
            return None;
        }
        run.idle(Duration::from_millis(50));
    }
}

/// Waits until `met` holds, looking again after everything that arrives.
fn until(run: &mut Run, patience: Duration, met: impl Fn(&Run) -> bool) -> bool {
    let end = Instant::now() + patience;
    while !met(run) {
        let Some(left) = end.checked_duration_since(Instant::now()) else {
            return false;
        };
        run.wait(left.min(Duration::from_millis(50)), |_| true);
    }
    true
}

/// A press as the app sends it: down, the character, up. The character's
/// own event carries it as its code too, where Windows reads it.
fn press(run: &Run, code: i32, at: Place, character: char, mods: u32) {
    let c = {
        let mut units = [0u16; 2];
        character.encode_utf16(&mut units)[0]
    };
    for kind in [KeyKind::Down, KeyKind::Char, KeyKind::Up] {
        run.send(ToHelper::Key(Key {
            kind,
            code: if kind == KeyKind::Char {
                c as i32
            } else {
                code
            },
            native: native(at),
            character: c,
            unmodified: c,
            modifiers: mods,
        }));
    }
}

fn type_char(run: &Run, character: char) {
    let mut units = [0u16; 2];
    let c = character.encode_utf16(&mut units)[0];
    run.send(ToHelper::Key(Key {
        kind: KeyKind::Char,
        code: c as i32,
        native: 0,
        character: c,
        unmodified: c,
        modifiers: 0,
    }));
}

/// Presses Tab (Shift+Tab with `back`) up to `times` times until focus
/// leaves the page; how many it took.
fn tab_out(run: &mut Run, back: bool, times: usize) -> Option<usize> {
    let mods = if back { modifiers::SHIFT } else { 0 };
    for pressed in 1..=times {
        press(run, 0x09, place::TAB, '\t', mods);
        let left = run.wait(Duration::from_millis(400), |e| {
            matches!(e, FromHelper::TakeFocus { .. })
        });
        if let Some(FromHelper::TakeFocus { next }) = left {
            assert_eq!(next, !back, "focus left the wrong way");
            return Some(pressed);
        }
    }
    None
}

/// The bytes a base64 text holds.
fn decoded_len(data: &str) -> usize {
    data.len() / 4 * 3 - data.bytes().rev().take_while(|b| *b == b'=').count()
}

/// One line of the printed report.
fn note(what: &str, value: String) {
    eprintln!("REPORT {what}: {value}");
}

fn cursors(run: &Run) -> Vec<u32> {
    run.said
        .iter()
        .filter_map(|e| match e {
            FromHelper::Cursor(c) => Some(*c),
            _ => None,
        })
        .collect()
}

/// The left channel of everything the page played.
fn sounded(run: &Run) -> Vec<f32> {
    let mut left = Vec::new();
    for e in &run.said {
        if let FromHelper::Audio {
            channels, samples, ..
        } = e
        {
            left.extend(samples.iter().copied().step_by((*channels).max(1) as usize));
        }
    }
    left
}

#[test]
#[ignore = "needs the engine pack and STELLARR_API_BIN"]
fn what_reaches_an_activity_through_the_engine() {
    let instance = Instance::start();
    let package = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/probe");
    let install = instance.install(&package, "probe");
    let launch = instance.launch(&install);
    // A microphone that is there, so that only a refusal keeps it out.
    let mut switches = instance.switches();
    switches.push("use-fake-device-for-media-stream".into());
    // As the app starts it: in the engine's sandbox on Windows.
    let mut run = Run::start("probe", APP_SANDBOX, &switches).unwrap();
    // The app's part of the session: calls go to the instance; the dock,
    // shared files and GIFs are answered here as the app would, and every
    // request is noted with the frame it came for.
    let seen: Rc<RefCell<Vec<(String, String)>>> = Rc::default();
    let (host, relayed, noted) = (&instance, launch.clone(), seen.clone());
    let mut kept = String::new();
    run.relay = Some(Box::new(move |body| {
        let message: Value = serde_json::from_str(body).unwrap_or_default();
        let kind = message["kind"].as_str().unwrap_or_default().to_owned();
        let (what, frame) = match kind.as_str() {
            "call" => (
                format!(
                    "call {}",
                    message["input"]["op"].as_str().unwrap_or_default()
                ),
                &message["input"]["frame"],
            ),
            _ => (kind.clone(), &message["frame"]),
        };
        let frame = frame.as_str().unwrap_or_default().to_owned();
        noted.borrow_mut().push((what, frame));
        let answer = |value: Value| (true, value.to_string());
        match kind.as_str() {
            "shell" => answer(json!({})),
            "filePut" => {
                kept = message["data"].as_str().unwrap_or_default().to_owned();
                answer(json!({
                    "id": "probe-file",
                    "name": message["name"],
                    "type": message["type"],
                    "size": decoded_len(&kept),
                    "author": null,
                    "createdAt": 0,
                }))
            }
            "fileGet" => answer(json!({"type": "application/octet-stream", "data": kept})),
            "gifSearch" => answer(json!({
                "items": [{"id": "abc123", "alt": "kot", "width": 200, "height": 150, "url": "https://x.test/a.gif"}],
                "offset": 0,
                "total": 1,
            })),
            "gifLoad" if message["gif"] == "abc123" => answer(json!({
                "type": "image/gif",
                "width": 200,
                "height": 150,
                "alt": "kot",
                "data": "R0lGODlhAQABAAAAACw=",
            })),
            "gifLoad" => (
                false,
                json!({"error": "No such GIF.", "status": 404, "code": "notFound"}).to_string(),
            ),
            _ => host.relay(&relayed, body),
        }
    }));
    let downloads = run.dir.join("downloads");
    let mut permissions = launch.permissions.clone();
    permissions.extend(["storage.shared".into(), "media.gifs".into()]);
    run.send(ToHelper::Resize {
        width: 800,
        height: 600,
        scale: 1.0,
    });
    run.send(ToHelper::Open(Open {
        origin: ORIGIN.into(),
        src: launch.src.clone(),
        title: "Probe".into(),
        permissions,
        embed_hosts: vec![],
        locale: "pl".into(),
        volume: 1.0,
        dock: true,
        files: true,
        gifs: true,
        player: false,
        downloads: downloads.display().to_string(),
    }));
    expect(&mut run, "ready", Duration::from_secs(30))
        .unwrap_or_else(|| panic!("probe not ready: {:?}", run.said));
    run.send(ToHelper::Focus(true));
    for what in ["codecs", "webgl2", "webgpu", "wasm", "scale"] {
        note(what, finding(&run, what).unwrap_or_default());
    }

    // The bridge from inside the activity: answered by the network, not by the app.
    for what in ["bridge", "bridge-worker"] {
        note(
            &format!("{what} from the frame"),
            expect(&mut run, what, Duration::from_secs(5)).unwrap_or_default(),
        );
    }
    run.idle(Duration::from_millis(500));
    assert_eq!(run.calls("probe-bridge"), 0, "the frame reached the bridge");
    assert!(
        run.shows(PAD, Duration::from_secs(30)).is_some(),
        "the page was not painted"
    );

    // Pointer: moves over the pad, the cursor the page asks for.
    for (x, y) in [(500, 200), (520, 210), (540, 220)] {
        run.send(ToHelper::Pointer {
            x,
            y,
            event: Pointer::Move,
            modifiers: 0,
        });
    }
    let end = Instant::now() + Duration::from_secs(5);
    while !findings(&run)
        .iter()
        .any(|(w, v)| w == "pointermove" && v == "[540,220]")
        && Instant::now() < end
    {
        run.idle(Duration::from_millis(50));
    }
    let moved = finding(&run, "pointermove");
    note("pointermove", format!("{moved:?}"));
    assert_eq!(moved.as_deref(), Some("[540,220]"));
    until(&mut run, SOON, |r| cursors(r).last() == Some(&1));
    note("cursor over pad", format!("{:?}", cursors(&run).last()));
    assert_eq!(cursors(&run).last(), Some(&1), "crosshair");

    // Click and its latency to a changed picture.
    let mut latencies = Vec::new();
    for _ in 0..10 {
        let before = run.pixel(600, 300);
        let sent = Instant::now();
        run.send(ToHelper::Pointer {
            x: 600,
            y: 300,
            event: Pointer::Down(Button::Left, 1),
            modifiers: modifiers::LEFT_BUTTON,
        });
        run.send(ToHelper::Pointer {
            x: 600,
            y: 300,
            event: Pointer::Up(Button::Left, 1),
            modifiers: 0,
        });
        let end = sent + Duration::from_secs(2);
        while run.pixel(600, 300) == before && Instant::now() < end {
            run.wait(Duration::from_millis(5), |e| {
                matches!(e, FromHelper::Frame { .. })
            });
        }
        latencies.push(sent.elapsed());
        run.idle(Duration::from_millis(50));
    }
    latencies.sort();
    note(
        "click to changed picture",
        format!("median {:?}, max {:?}", latencies[5], latencies[9]),
    );
    note(
        "pointerdown",
        finding(&run, "pointerdown").unwrap_or_default(),
    );
    note("click", finding(&run, "click").unwrap_or_default());
    assert_eq!(finding(&run, "click").as_deref(), Some("[600,300,1]"));

    // Wheel.
    run.send(ToHelper::Wheel {
        x: 600,
        y: 300,
        dx: 0,
        dy: -120,
        modifiers: 0,
    });
    note(
        "wheel dy=-120",
        format!("{:?}", expect(&mut run, "wheel", Duration::from_secs(3))),
    );

    // Text: a key with its code, Polish letters, then a composition.
    run.send(ToHelper::Pointer {
        x: 100,
        y: 160,
        event: Pointer::Move,
        modifiers: 0,
    });
    run.idle(Duration::from_millis(200));
    note("cursor over input", format!("{:?}", cursors(&run).last()));
    run.click(100, 160);
    assert!(
        expect(&mut run, "typing", SOON).is_some(),
        "the click did not reach the text field"
    );
    press(&run, 0x41, place::A, 'a', 0);
    press(&run, 0x5A, place::Z, 'ż', modifiers::ALT_GR);
    for c in ['ą', 'ę', 'ł', 'Ż'] {
        type_char(&run, c);
    }
    let holds = |text: &'static str| move |r: &Run| finding(r, "input").as_deref() == Some(text);
    until(&mut run, SOON, holds("\"ażąęłŻ\""));
    note(
        "keydown",
        format!(
            "{:?}",
            findings(&run)
                .iter()
                .filter(|(w, _)| w == "keydown")
                .map(|(_, v)| v.clone())
                .collect::<Vec<_>>()
        ),
    );
    let typed = finding(&run, "input");
    note("typed", format!("{typed:?}"));
    assert_eq!(typed.as_deref(), Some("\"ażąęłŻ\""));
    run.send(ToHelper::Compose {
        text: "z".into(),
        cursor: 1,
    });
    run.send(ToHelper::Compose {
        text: "ź".into(),
        cursor: 1,
    });
    until(&mut run, SOON, |r| {
        finding(r, "compositionupdate").as_deref() == Some("\"ź\"")
    });
    run.send(ToHelper::Commit { text: "ź".into() });
    until(&mut run, SOON, |r| finding(r, "compositionend").is_some());
    until(&mut run, SOON, holds("\"ażąęłŻź\""));
    let composed: Vec<String> = findings(&run)
        .into_iter()
        .filter(|(w, _)| w.starts_with("composition"))
        .map(|(w, v)| format!("{w} {v}"))
        .collect();
    note("composition", format!("{composed:?}"));
    let typed = finding(&run, "input");
    note("after composition", format!("{typed:?}"));
    assert_eq!(typed.as_deref(), Some("\"ażąęłŻź\""));

    // Focus leaves and comes back.
    run.send(ToHelper::Focus(false));
    run.idle(Duration::from_millis(300));
    run.send(ToHelper::Focus(true));
    run.idle(Duration::from_millis(300));
    let focus: Vec<String> = findings(&run)
        .into_iter()
        .filter(|(w, _)| w == "focus" || w == "blur")
        .map(|(w, _)| w)
        .collect();
    note("focus events", format!("{focus:?}"));

    // Sound: a 440 Hz tone at half level, as PCM through the audio handler.
    run.click(110, 40);
    // A second and a half of it at 48 kHz.
    until(&mut run, SOON, |r| sounded(r).len() >= 72_000);
    run.click(110, 40);
    until(&mut run, SOON, |r| {
        finding(r, "tone").as_deref() == Some("\"stopped\"")
    });
    note("tone", finding(&run, "tone").unwrap_or_default());
    let start = run.said.iter().find_map(|e| match e {
        FromHelper::AudioStart { rate, channels } => Some((*rate, *channels)),
        _ => None,
    });
    let left = sounded(&run);
    let stopped = run.said.contains(&FromHelper::AudioStop);
    let rms = (left.iter().map(|s| s * s).sum::<f32>() / left.len().max(1) as f32).sqrt();
    // Frequency over the part that sounds, without the silence after it.
    let first = left.iter().position(|s| s.abs() > 0.05).unwrap_or(0);
    let last = left.iter().rposition(|s| s.abs() > 0.05).unwrap_or(0);
    let tone = &left[first..last.max(first)];
    let crossings = tone
        .windows(2)
        .filter(|w| (w[0] < 0.0) != (w[1] < 0.0))
        .count();
    let (rate, _) = start.unwrap_or_default();
    let seconds = left.len() as f32 / rate.max(1) as f32;
    let sounding = tone.len() as f32 / rate.max(1) as f32;
    let frequency = crossings as f32 / 2.0 / sounding.max(f32::EPSILON);
    note(
        "audio",
        format!(
            "start {start:?}, {} frames ({seconds:.2} s, {sounding:.2} s sounding), rms {rms:.3}, ~{frequency:.0} Hz, stop {stopped}",
            left.len()
        ),
    );
    assert!(start.is_some() && rms > 0.1, "no sound");
    assert!((420.0..460.0).contains(&frequency), "{frequency} Hz");

    // Pointer lock, after a click on its button.
    run.click(310, 40);
    run.idle(Duration::from_millis(500));
    for dx in [5, 10, 15] {
        run.send(ToHelper::Pointer {
            x: 600 + dx,
            y: 300,
            event: Pointer::Move,
            modifiers: 0,
        });
    }
    run.idle(Duration::from_millis(500));
    note("lock", finding(&run, "lock").unwrap_or_default());
    note(
        "lockchange",
        finding(&run, "lockchange").unwrap_or_default(),
    );
    note("lockerror", finding(&run, "lockerror").unwrap_or_default());
    note(
        "lockedmove",
        finding(&run, "lockedmove").unwrap_or_default(),
    );

    // Full screen.
    run.click(510, 40);
    run.idle(Duration::from_secs(1));
    note(
        "fullscreen",
        format!(
            "{:?}",
            findings(&run)
                .iter()
                .filter(|(w, _)| w == "fullscreen")
                .collect::<Vec<_>>()
        ),
    );
    note(
        "fullscreen messages",
        format!(
            "{:?}",
            run.said
                .iter()
                .filter(|e| matches!(e, FromHelper::Fullscreen(_)))
                .collect::<Vec<_>>()
        ),
    );

    // Download, twice: saved in the app's folder, the second beside the
    // first. Then the clipboard, window.open, top navigation, a select list.
    let mut saved = Vec::new();
    for _ in 0..2 {
        run.click(710, 40);
        let download = run.wait(Duration::from_secs(5), |e| {
            matches!(e, FromHelper::Download { .. })
        });
        note("download message", format!("{download:?}"));
        let done = run.wait(Duration::from_secs(10), |e| {
            matches!(e, FromHelper::Downloaded { .. })
        });
        note("downloaded", format!("{done:?}"));
        if let Some(FromHelper::Downloaded { name, path }) = done {
            saved.push((name, path));
        }
    }
    let files: Vec<String> = std::fs::read_dir(&downloads)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    note("download folder", format!("{files:?}"));
    run.click(110, 100);
    run.idle(Duration::from_secs(1));
    run.click(310, 100);
    expect(&mut run, "open", SOON);
    run.click(510, 100);
    run.idle(Duration::from_millis(500));
    run.click(710, 100);
    run.idle(Duration::from_secs(1));
    for what in ["file", "microphone"] {
        expect(&mut run, what, SOON);
    }
    for what in ["download", "clipboard", "open", "nav", "file", "microphone"] {
        note(what, finding(&run, what).unwrap_or_default());
    }
    // What no page reaches, whatever the sandbox: a popup, the top window
    // and a file of this computer. Findings are JSON strings.
    let text = |what: &str| finding(&run, what).map(|v| v.trim_matches('"').to_owned());
    assert_eq!(text("open").as_deref(), Some("null"));
    assert!(
        !run.said.iter().any(|e| matches!(e,
            FromHelper::Loaded { main: true, url, .. } if url.starts_with("https://example.com"))),
        "the top window left the host page"
    );
    assert!(
        text("file").is_some_and(|v| v.starts_with("refused")),
        "{:?}",
        text("file")
    );
    assert!(
        !run.said.iter().any(|e| matches!(e,
            FromHelper::Loaded { url, .. } if url.starts_with("file:"))),
        "a frame loaded a file of this computer"
    );
    // A permission the frame's `allow` does not give, as on the web: the
    // microphone is there, and the page is refused it.
    let microphone = text("microphone").unwrap_or_default();
    assert!(
        matches!(
            microphone.as_str(),
            "denied NotAllowedError" | "denied SecurityError"
        ),
        "{microphone}"
    );
    let engine: Vec<String> = run
        .said
        .iter()
        .filter_map(|e| match e {
            FromHelper::Download { .. }
            | FromHelper::Denied { .. }
            | FromHelper::Refused { .. } => Some(format!("{e:?}")),
            FromHelper::Console { source, text, .. }
                if source == "engine" || !text.starts_with("probe ") =>
            {
                Some(format!("console {source}: {}", text.trim()))
            }
            _ => None,
        })
        .collect();
    note("engine messages", format!("{engine:#?}"));
    if let Some(dir) = support::shots() {
        run.save(&dir.join("probe.ppm"));
    }
    assert_eq!(
        saved
            .iter()
            .map(|(name, _)| name.as_str())
            .collect::<Vec<_>>(),
        ["probe.txt", "probe (1).txt"]
    );
    // The same file, however the engine spells its folder: Windows may give
    // the temporary folder's long name where the app gave its short one.
    for (name, path) in &saved {
        let same = |p: &Path| std::fs::canonicalize(p).unwrap();
        assert_eq!(same(Path::new(path)), same(&downloads.join(name)));
        assert_eq!(std::fs::read_to_string(path).unwrap(), "probe");
        // It is no program where a mode says so.
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            assert_eq!(std::fs::metadata(path).unwrap().mode() & 0o111, 0);
        }
        // Windows knows it for a file from the internet.
        #[cfg(windows)]
        {
            let mark = std::fs::read(format!("{path}:Zone.Identifier")).unwrap();
            assert!(
                String::from_utf8_lossy(&mark).contains("ZoneId=3"),
                "{mark:?}"
            );
        }
    }

    // The session, answered by the app through the host page: the dock, a
    // 16 MiB shared file there and back, and GIFs. A click on the page's
    // empty part closes the select list first.
    run.click(100, 500);
    run.idle(Duration::from_millis(300));
    run.click(310, 420);
    let session = |run: &mut Run, what: &str, seconds: u64| {
        let value = expect(run, what, Duration::from_secs(seconds)).unwrap_or_default();
        note(what, value.clone());
        value
    };
    let opened = session(&mut run, "session-open", 15);
    let shell = session(&mut run, "session-shell", 10);
    run.send(ToHelper::Push {
        body: r#"{"shell":{"dock":{"fullscreen":true,"visible":true,"held":true,"height":48}}}"#
            .into(),
    });
    let dock = session(&mut run, "session-dock", 10);
    let started = Instant::now();
    let put = session(&mut run, "session-put", 60);
    let got = session(&mut run, "session-get", 60);
    note("16 MiB there and back", format!("{:?}", started.elapsed()));
    let gifs = session(&mut run, "session-gifs", 10);
    let gif = session(&mut run, "session-gif", 10);
    let refused = session(&mut run, "session-gif-refused", 10);
    let seen = seen.borrow().clone();
    note("bridge requests", format!("{seen:?}"));
    let opened: Value = serde_json::from_str(&opened).unwrap_or_default();
    assert_eq!(
        opened["shell"],
        json!({"dock": {"fullscreen": false, "visible": false, "held": false, "height": 0}})
    );
    assert_eq!(opened["storageFiles"], json!(true));
    assert_eq!(shell, "{}");
    assert_eq!(
        serde_json::from_str::<Value>(&dock).unwrap_or_default(),
        json!({"fullscreen": true, "visible": true, "held": true, "height": 48})
    );
    let put: Value = serde_json::from_str(&put).unwrap_or_default();
    assert_eq!(put["size"], json!(16 << 20), "{put}");
    let got: Value = serde_json::from_str(&got).unwrap_or_default();
    assert_eq!(got["size"], json!(16 << 20), "{got}");
    assert_eq!(got["same"], json!(true), "{got}");
    let gifs: Value = serde_json::from_str(&gifs).unwrap_or_default();
    assert_eq!(
        gifs,
        json!({"items": [{"id": "abc123", "alt": "kot", "width": 200, "height": 150}], "offset": 0, "total": 1})
    );
    let gif: Value = serde_json::from_str(&gif).unwrap_or_default();
    assert_eq!(
        gif,
        json!({"type": "image/gif", "bytes": 14, "width": 200, "alt": "kot"})
    );
    let refused: Value = serde_json::from_str(&refused).unwrap_or_default();
    assert_eq!(refused["code"], json!("notFound"), "{refused}");
    // Shared files go for the frame whose calls carry the same id.
    let frame_of = |what: &str| {
        seen.iter()
            .find(|(w, _)| w == what)
            .map(|(_, f)| f.clone())
            .unwrap_or_default()
    };
    let frame = frame_of("call open");
    assert!(!frame.is_empty(), "{seen:?}");
    assert_eq!(frame_of("filePut"), frame);
    assert_eq!(frame_of("fileGet"), frame);

    // Device scale 2 with the same layout: the page's own scale, where a
    // move in physical pixels lands, and a click that changes the picture.
    run.click(100, 500);
    run.idle(Duration::from_millis(300));
    run.send(ToHelper::Resize {
        width: 1600,
        height: 1200,
        scale: 2.0,
    });
    let end = Instant::now() + Duration::from_secs(5);
    while (finding(&run, "scale").as_deref() != Some("2") || run.picture.width != 1600)
        && Instant::now() < end
    {
        run.idle(Duration::from_millis(50));
    }
    note(
        "scale 2",
        format!(
            "page {:?}, picture {}x{}",
            finding(&run, "scale"),
            run.picture.width,
            run.picture.height
        ),
    );
    let seen = findings(&run).len();
    for (x, y) in [(1060, 460), (1080, 480), (1100, 500)] {
        run.send(ToHelper::Pointer {
            x,
            y,
            event: Pointer::Move,
            modifiers: 0,
        });
    }
    let end = Instant::now() + Duration::from_secs(5);
    let landed = loop {
        let moves: Vec<String> = findings(&run)[seen..]
            .iter()
            .filter(|(w, _)| w == "pointermove")
            .map(|(_, v)| v.clone())
            .collect();
        if moves.iter().any(|v| v == "[550,250]") || Instant::now() > end {
            break moves;
        }
        run.idle(Duration::from_millis(50));
    };
    note("pointermove at scale 2", format!("{landed:?}"));
    let before = run.pixel(1220, 620);
    run.click(1220, 620);
    let changed = until(&mut run, SOON, |r| r.pixel(1220, 620) != before);
    until(&mut run, SOON, |r| {
        finding(r, "click").as_deref() == Some("[610,310,1]")
    });
    note(
        "click at scale 2",
        format!(
            "{:?}, picture changed {changed}",
            finding(&run, "click").unwrap_or_default()
        ),
    );
    if let Some(dir) = support::shots() {
        run.save(&dir.join("probe-2x.ppm"));
    }
    assert_eq!(finding(&run, "scale").as_deref(), Some("2"));
    assert!(landed.iter().any(|v| v == "[550,250]"), "{landed:?}");
    assert_eq!(finding(&run, "click").as_deref(), Some("[610,310,1]"));
    assert!(changed, "the click at scale 2 left the picture as it was");
    assert!(
        run.said
            .iter()
            .any(|e| matches!(e, FromHelper::Download { name, .. } if name == "probe.txt")),
        "no download reported"
    );

    // Last, since focus leaves the page: Tab from the text field past the
    // page's last control, then Shift+Tab past its first.
    run.click(400, 320);
    run.idle(Duration::from_millis(200));
    let forward = tab_out(&mut run, false, 10);
    note(
        "take focus forward",
        format!("after {forward:?} Tab presses"),
    );
    run.click(400, 320);
    run.idle(Duration::from_millis(200));
    let back = tab_out(&mut run, true, 20);
    note(
        "take focus back",
        format!("after {back:?} Shift+Tab presses"),
    );
    assert!(forward.is_some(), "Tab never moved focus out of the page");
    assert!(
        back.is_some(),
        "Shift+Tab never moved focus out of the page"
    );
}
