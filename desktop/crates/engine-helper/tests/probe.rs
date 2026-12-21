//! What reaches an activity through the engine and what comes back: input,
//! text and composition, cursors, sound, pointer lock, full screen,
//! downloads, the clipboard, popups, codecs, the bridge seen from the frame
//! and input at device scale 2. The probe package (`tests/probe`) logs each
//! finding to the console as `probe <what> <json>`; the test drives it and
//! prints a report. Needs the engine pack, `STELLARR_API_BIN` and `sqlite3`.
#![cfg(target_os = "linux")]

mod support;

use std::path::Path;
use std::time::{Duration, Instant};
use stellarr_engine::wire::{Button, Key, KeyKind, Pointer, modifiers};
use stellarr_engine::{FromHelper, Open, ToHelper};
use support::Run;
use support::instance::{Instance, ORIGIN};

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

fn press(run: &Run, code: i32, native: i32, character: char, mods: u32) {
    let c = {
        let mut units = [0u16; 2];
        character.encode_utf16(&mut units)[0]
    };
    for kind in [KeyKind::Down, KeyKind::Char, KeyKind::Up] {
        run.send(ToHelper::Key(Key {
            kind,
            code,
            native,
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

#[test]
#[ignore = "needs the engine pack, STELLARR_API_BIN and sqlite3"]
fn what_reaches_an_activity_through_the_engine() {
    let instance = Instance::start();
    let package = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/probe");
    let install = instance.install(&package, "probe");
    let launch = instance.launch(&install);
    let mut run = Run::start("probe", false, &instance.switches()).unwrap();
    let (host, relayed) = (&instance, launch.clone());
    run.relay = Some(Box::new(move |body| host.relay(&relayed, body)));
    run.send(ToHelper::Resize {
        width: 800,
        height: 600,
        scale: 1.0,
    });
    run.send(ToHelper::Open(Open {
        origin: ORIGIN.into(),
        src: launch.src.clone(),
        title: "Probe".into(),
        permissions: launch.permissions.clone(),
        embed_hosts: vec![],
        locale: "pl".into(),
        volume: 1.0,
        ..Default::default()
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
    run.idle(Duration::from_millis(200));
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
    run.idle(Duration::from_millis(200));
    press(&run, 0x41, 38, 'a', 0);
    press(&run, 0x5A, 52, 'ż', modifiers::ALT_GR);
    for c in ['ą', 'ę', 'ł', 'Ż'] {
        type_char(&run, c);
    }
    run.idle(Duration::from_millis(500));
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
    run.idle(Duration::from_millis(300));
    run.send(ToHelper::Commit { text: "ź".into() });
    run.idle(Duration::from_millis(500));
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
    run.idle(Duration::from_secs(2));
    run.click(110, 40);
    run.idle(Duration::from_millis(500));
    note("tone", finding(&run, "tone").unwrap_or_default());
    let start = run.said.iter().find_map(|e| match e {
        FromHelper::AudioStart { rate, channels } => Some((*rate, *channels)),
        _ => None,
    });
    let mut left: Vec<f32> = Vec::new();
    for e in &run.said {
        if let FromHelper::Audio {
            channels, samples, ..
        } = e
        {
            left.extend(samples.iter().copied().step_by((*channels).max(1) as usize));
        }
    }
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

    // Download, clipboard, window.open, top navigation, a select list.
    run.click(710, 40);
    let download = run.wait(Duration::from_secs(5), |e| {
        matches!(e, FromHelper::Download { .. })
    });
    note("download message", format!("{download:?}"));
    run.click(110, 100);
    run.idle(Duration::from_secs(1));
    run.click(310, 100);
    run.idle(Duration::from_millis(500));
    run.click(510, 100);
    run.idle(Duration::from_millis(500));
    run.click(710, 100);
    run.idle(Duration::from_secs(1));
    for what in ["download", "clipboard", "open", "nav"] {
        note(what, finding(&run, what).unwrap_or_default());
    }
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
    let end = Instant::now() + Duration::from_secs(2);
    while run.pixel(1220, 620) == before && Instant::now() < end {
        run.idle(Duration::from_millis(20));
    }
    let changed = run.pixel(1220, 620) != before;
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
}
