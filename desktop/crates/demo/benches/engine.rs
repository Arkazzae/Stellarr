#![forbid(unsafe_code)]

use std::hint::black_box;
use std::time::Instant;
use stellarr_demo::{ChatScene, Event};
use stellarr_ui::{
    paint::Surface,
    text::wrap,
    timeline::{Tall, Timeline},
};

const WARMUP: usize = 20;
const SAMPLES: usize = 201;

fn measure<T>(
    name: &str,
    batch: usize,
    mut setup: impl FnMut() -> T,
    mut run: impl FnMut(&mut T, usize),
) {
    // A comma-separated STELLARR_CASES selects cases by substring, so paired
    // runs can repeat only the measurements being compared.
    if let Some(cases) = std::env::var_os("STELLARR_CASES")
        && !cases.to_string_lossy().split(',').any(|c| name.contains(c))
    {
        return;
    }
    let mut samples = Vec::with_capacity(SAMPLES);
    for sample in 0..WARMUP + SAMPLES {
        let mut state = setup();
        let start = Instant::now();
        for i in 0..batch {
            run(black_box(&mut state), i);
        }
        black_box(&state);
        let ns = start.elapsed().as_nanos() as f64 / batch as f64;
        if sample >= WARMUP {
            samples.push(ns);
        }
    }
    samples.sort_unstable_by(f64::total_cmp);
    let [p50, p95, p99] = [50, 95, 99].map(|p| samples[(SAMPLES * p).div_ceil(100) - 1]);
    if std::env::var_os("STELLARR_JSON").is_some() {
        println!(
            r#"{{"case":"{name}","unit":"ns/op","samples":{SAMPLES},"warmup":{WARMUP},"batch":{batch},"p50":{p50:.2},"p95":{p95:.2},"p99":{p99:.2}}}"#
        );
    } else {
        println!("{name:38} {batch:6} {p50:12.1} {p95:12.1} {p99:12.1}");
    }
}

fn timeline(rows: usize) {
    let heights: Vec<_> = (0..rows)
        .map(|i| Tall::px(52 + (i * 13 % 6) as u32 * 18))
        .collect();
    let setup = || {
        let mut t = Timeline::new(&heights, 800);
        t.scroll_to(t.offset() / 2);
        t
    };
    let mut check = setup();
    let anchor = check.visible().start;
    let y = check.row_y(anchor);
    check.set_height(0, Tall::px(100));
    check.append(&[Tall::px(70)]);
    check.prepend(&[Tall::px(80); 16]);
    assert_eq!(check.len(), rows + 17);
    assert_eq!(check.row_y(anchor + 16), y);
    assert_eq!(check.visible().start, anchor + 16);

    measure(&format!("scroll + visible / {rows}"), 256, setup, |t, _| {
        t.scroll_by(37);
        let range = t.visible();
        black_box((t.row_y(range.start), range));
    });
    measure(&format!("height edit / {rows}"), 256, setup, |t, i| {
        let row = i * 379 % rows;
        t.set_height(row, t.tall(row).grown(18));
    });
    measure(
        &format!("append 1 + prepend 16 / {rows}"),
        1,
        setup,
        |t, _| {
            t.append(black_box(&[Tall::px(76)]));
            t.prepend(black_box(&heights[..16]));
        },
    );
    measure(
        &format!("append 1 + prepend 200 / {rows}"),
        1,
        setup,
        |t, _| {
            t.append(black_box(&[Tall::px(76)]));
            t.prepend(black_box(&heights[..200]));
        },
    );
}

fn painting(width: u32, height: u32) {
    let mut surface = Surface::new(width, height);
    let mut reference = Surface::new(width, height);
    let mut chat = ChatScene::new(width, height, 10_000);
    chat.draw(&mut surface);
    let before = surface.pixels().to_vec();
    for delta in [-37, 12, -1, 50, 0, -2000, 111, -2_000_000, 20, 2_000_000] {
        chat.scroll_and_draw(&mut surface, delta);
        if delta == -37 {
            assert_ne!(before, surface.pixels(), "scroll should change pixels");
        }
        chat.draw(&mut reference);
        assert!(
            reference.pixels() == surface.pixels(),
            "scroll mismatch at {delta}"
        );
    }

    for kind in ["full", "messages", "incremental"] {
        let mut scene = ChatScene::new(width, height, 10_000);
        scene.draw(&mut surface);
        measure(
            &format!("scroll + {kind} / {width}x{height}"),
            1,
            || (),
            |_, _| {
                if kind == "incremental" {
                    scene.scroll_and_draw(&mut surface, -17);
                } else {
                    scene.scroll_by(-17);
                    if kind == "full" {
                        scene.draw(&mut surface);
                    } else {
                        scene.draw_messages(&mut surface);
                    }
                }
                black_box(surface.pixels());
            },
        );
        scene.draw(&mut reference);
        assert!(
            reference.pixels() == surface.pixels(),
            "{kind} repaint mismatch"
        );
    }
}

// Keep real wire messages shared across snapshots. Swap a prebuilt edit so
// the measured operation includes projection and layout, excluding JSON and I/O.
// The offline provider has no receiver, HTTP client, decoded frames or worker.
fn live(kind: &str) {
    use std::sync::Arc;
    use stellarr_client::Message as Wire;
    use stellarr_demo::Message;
    let connected = || {
        let mut scene =
            ChatScene::connected(1280, 720, "Klub".into(), "Ja".into(), vec!["ogólny".into()]);
        if matches!(kind, "provider" | "cards" | "gif") {
            scene.gif_update(stellarr_client::gifs::offline_ready());
        }
        scene
    };
    let mut rows: Vec<_> = (0..1000)
        .map(|i| {
            let mut row = Wire {
                id: format!("msg-{i:016}"),
                channel_id: "a".into(),
                content: format!("Kto idzie dziś na nocny spacer? Grupa {i}"),
                created_at: format!("2026-12-19T{:02}:{:02}:00Z", i / 60, i % 60),
                ..Wire::default()
            };
            row.author.id = format!("user-{}", i / 3 % 5);
            row.author.display_name = format!("Emil {}", i / 3 % 5);
            if kind != "plain" && i % 10 == 9 {
                row.content = "Mapa https://mapy.example/noc".into();

                if kind == "gif" {
                    row.content = format!("https://orbit.example/g/star-{i}");
                } else if kind == "cards" {
                    use stellarr_client::chat_ops::Embed;
                    row.embeds = vec![Embed {
                        url: "https://mapy.example/noc".into(),
                        domain: "mapy.example".into(),
                        title: Some("Nocna wyprawa do obserwatorium".into()),
                        description: Some("Spokojna trasa przez las. Długość 12 km.".into()),
                        ..Embed::default()
                    }];
                }
            }
            Arc::new(row)
        })
        .collect();
    let sync = |scene: &mut ChatScene, rows: &[Arc<Wire>]| {
        scene.snapshot(
            0,
            rows.iter().map(|m| {
                let like = m
                    .reactions
                    .iter()
                    .find(|r| r.emoji == stellarr_client::HEART);
                Message {
                    raw: Some(m),
                    id: &m.id,
                    name: &m.author.display_name,
                    author_id: &m.author.id,
                    created_at: &m.created_at,
                    content: &m.content,
                    own: m.author.id == "me",
                    edited: m.edited_at.is_some(),
                    likes: like.map_or(0, |r| r.count),
                    liked: like.is_some_and(|r| r.mine),
                    reply: m.reply_to.as_ref().map(|q| q.preview.as_str()),
                }
            }),
            false,
        )
    };
    measure(
        &format!("live {kind} / initial 1000"),
        1,
        connected,
        |scene, _| {
            sync(scene, black_box(&rows));
        },
    );
    let mut scene = connected();
    sync(&mut scene, &rows);
    measure(
        &format!("live {kind} / reflow 1000"),
        1,
        || (),
        |_, _| {
            scene.resize(420, 580);
            scene.resize(1280, 720);
            black_box(&scene);
        },
    );

    let mut edit = rows[999].clone();
    Arc::make_mut(&mut edit).content.insert_str(0, "Edit ");
    for changes in [0, 1] {
        measure(
            &format!("live {kind} / 1000 / {changes} edits"),
            8,
            || (),
            |_, _| {
                if changes == 1 {
                    std::mem::swap(&mut rows[999], &mut edit);
                }
                sync(black_box(&mut scene), black_box(&rows));
            },
        );
    }
    let mut now = 0;
    measure(
        &format!("live {kind} / tick"),
        128,
        || (),
        |_, _| {
            now += 16;
            black_box(black_box(&mut scene).tick(now));
        },
    );
    let mut recorder = Surface::recorder(1280, 720);
    measure(
        &format!("live {kind} / scroll + tick + record"),
        32,
        || (),
        |_, frame| {
            if frame == 0 {
                scene.scroll_by(i64::MAX);
            }
            now += 16;
            scene.event(Event::Scroll(-17), now);
            black_box(scene.tick(now));
            recorder.reset();
            scene.draw(&mut recorder);
            black_box(recorder.commands());
        },
    );
}

/// Typing at the end of a wrapped draft with 1,000 rows above, then
/// recording the frame. Each batch types 32 characters, crossing a wrap.
fn composer(width: u32, height: u32) {
    use stellarr_demo::Message;
    let bodies: Vec<_> = (0..1000)
        .map(|i| {
            (
                format!("m{i}"),
                format!("Kto idzie dziś na nocny spacer? Grupa {i}"),
            )
        })
        .collect();
    let mut recorder = Surface::recorder(width, height);
    measure(
        &format!("composer type + record / {width}x{height}"),
        32,
        || {
            let mut scene = ChatScene::connected(
                width,
                height,
                "Klub".into(),
                "Ja".into(),
                vec!["ogólny".into()],
            );
            scene.snapshot(
                0,
                bodies.iter().map(|(id, content)| Message {
                    raw: None,
                    id,
                    name: "Emil",
                    author_id: "emil",
                    created_at: "2026-12-19 18:00",
                    content,
                    own: false,
                    edited: false,
                    likes: 0,
                    liked: false,
                    reply: None,
                }),
                false,
            );
            let field = Event::Move(width as i32 / 2, height as i32 - 50);
            for press in [field, Event::Down, Event::Up] {
                scene.event(press, 0);
            }
            scene.event(
                Event::Text("Spotkajmy się o 20:30 przy zachodniej bramie, potem ".into()),
                0,
            );
            scene
        },
        |scene, i| {
            scene.event(Event::Text(if i % 6 == 5 { " " } else { "a" }.into()), 0);
            recorder.reset();
            scene.draw(&mut recorder);
            black_box(recorder.commands());
        },
    );
}

fn main() {
    let mut sprites = Surface::recorder(800, 60);
    let mut fallback = || {
        sprites.reset();
        stellarr_ui::text::draw(
            &mut sprites,
            0,
            0,
            "東京 🌙 · Κυριακή · Добрий день",
            15,
            stellarr_ui::paint::Color::rgb(255, 255, 255),
        );
        black_box(sprites.sprites());
    };
    let cold = Instant::now();
    fallback();
    eprintln!(
        "cold fallback (system font discovery + drawing) {:?}",
        cold.elapsed()
    );
    measure("warm fallback draw", 32, || (), |_, _| fallback());
    if std::env::var_os("STELLARR_JSON").is_none() {
        println!(
            "Wall time in ns/op | {WARMUP} warmups, {SAMPLES} samples | percentiles of batch means"
        );
        println!(
            "{:38} {:>6} {:>12} {:>12} {:>12}",
            "Case", "Batch", "p50", "p95", "p99"
        );
    }
    for rows in [1_000, 10_000] {
        timeline(rows);
    }
    for (label, body) in [
        (
            "latin",
            "Spotkajmy się o 20:30 przy zachodniej bramie. Stamtąd pójdziemy na wzgórze.",
        ),
        ("arabic", "مرحباً بكم في النادي، كيف حالكم اليوم؟"),
        ("mixed", "See you at 19:30 — غداً نلتقي في الحديقة"),
    ] {
        measure(
            &format!("{label} wrap 225"),
            16,
            || (),
            |_, _| {
                for line in wrap(black_box(body), 15, 225) {
                    black_box(line);
                }
            },
        );
        measure(
            &format!("{label} record"),
            16,
            || (),
            |_, _| {
                sprites.reset();
                stellarr_ui::text::draw(
                    &mut sprites,
                    0,
                    0,
                    body,
                    15,
                    stellarr_ui::paint::Color::rgb(255, 255, 255),
                );
                black_box(sprites.commands());
            },
        );
    }
    let body = "Spotkajmy się o 20:30 przy zachodniej bramie. Stamtąd pójdziemy na wzgórze obok starego obserwatorium. Pamiętajcie o latarkach i ciepłych ubraniach!";
    assert!(wrap(body, 15, 420).count() >= 2);
    measure(
        "wrap body / 420px",
        64,
        || (),
        |_, _| {
            for line in wrap(black_box(body), 15, 420) {
                black_box(line);
            }
        },
    );
    for rows in [1_000, 10_000] {
        measure(
            &format!("prepare {rows} rows / 1280x720"),
            1,
            || None,
            |state, _| {
                *state = Some(ChatScene::new(1280, 720, black_box(rows)));
            },
        );
        let mut scene = ChatScene::new(1280, 720, rows);
        measure(
            &format!("reflow {rows} rows / 420px round trip"),
            1,
            || (),
            |_, _| {
                scene.resize(420, 580);
                scene.resize(1280, 720);
                black_box(&scene);
            },
        );
    }
    let ids = (0..10_001).map(|i| i.to_string()).collect::<Vec<_>>();
    let rows = ids
        .iter()
        .map(|id| stellarr_demo::Message {
            raw: None,
            id,
            name: "Jan",
            created_at: "2026-01-01T10:00:00Z",
            content: body,
            edited: false,
            own: false,
            reply: None,
            likes: 0,
            liked: false,
            author_id: "u",
        })
        .collect::<Vec<_>>();
    let mixed = [
        "Tekst **ważny** i *kursywa* • ||podpowiedź do zagadki||",
        "Przykład\n```rust\nfn main() {\n    let x = 23;\n}\n```\nWynik",
        "Dokumentacja [tutaj](https://example.org/docs) i ~~stara nazwa~~",
        body,
    ];
    let entries = rows[..1000]
        .iter()
        .copied()
        .enumerate()
        .map(|(i, mut row)| {
            row.content = mixed[i % mixed.len()];
            row
        })
        .collect::<Vec<_>>();
    let prepare = || {
        let mut scene =
            ChatScene::connected(1280, 720, "Klub".into(), "Ja".into(), vec!["ogólny".into()]);
        scene.snapshot(0, entries.iter().copied(), true);
        scene
    };
    measure(
        "prepare 1000 mixed Markdown + code",
        1,
        || None,
        |state, _| *state = Some(prepare()),
    );
    let mut scene = prepare();
    measure(
        "reflow 1000 mixed / 420px round trip",
        1,
        || (),
        |_, _| {
            scene.resize(420, 580);
            scene.resize(1280, 720);
            black_box(&scene);
        },
    );
    measure(
        "record mixed transcript / 1280x720",
        16,
        || Surface::recorder(1280, 720),
        |surface, _| {
            surface.reset();
            scene.draw(surface);
            black_box(surface.commands());
        },
    );
    measure(
        "merge live snapshot / 10000 + 1",
        1,
        || {
            let mut scene = ChatScene::connected(
                1280,
                720,
                "Klub".into(),
                "Lena".into(),
                vec!["ogólny".into()],
            );
            scene.snapshot(0, rows[..10000].iter().copied(), true);
            scene
        },
        |scene, _| scene.snapshot(0, rows.iter().copied(), true),
    );
    let mut scene = ChatScene::new(1280, 720, 10_000);
    let mut now_ms = 0;
    measure(
        "idle tick",
        256,
        || (),
        |_, _| {
            now_ms += 1;
            black_box(black_box(&mut scene).tick(now_ms));
        },
    );
    measure(
        "pointer crossing",
        256,
        || (),
        |_, i| {
            now_ms += 1;
            black_box(scene.event(Event::Move(40, 140 + 44 * (i as i32 % 4)), now_ms));
        },
    );
    let mut recorder = Surface::recorder(1280, 720);
    measure(
        "record draw list / 1280x720",
        1,
        || (),
        |_, _| {
            recorder.reset();
            scene.draw(&mut recorder);
            black_box(recorder.commands());
        },
    );
    // Match the native --benchmark viewport, input and frame count. A
    // batch spans the same 120-frame scroll on every sample, independent
    // of GPU driver scheduling, presentation and timer precision.
    let mut scene = ChatScene::new(1280, 800, 10_000);
    let mut recorder = Surface::recorder(1280, 800);
    measure(
        "scroll + tick + record / 1280x800",
        120,
        || (),
        |_, frame| {
            if frame == 0 {
                scene.scroll_by(i64::MAX);
            }
            now_ms += 16;
            scene.event(Event::Scroll(-17), now_ms);
            black_box(scene.tick(now_ms));
            recorder.reset();
            scene.draw(&mut recorder);
            black_box(recorder.commands());
        },
    );
    for kind in ["plain", "links", "provider", "cards", "gif"] {
        live(kind);
    }
    for (width, height) in [(1280, 720), (680, 700), (320, 700)] {
        composer(width, height);
    }
    painting(1280, 720);
    painting(1920, 1080);
}
