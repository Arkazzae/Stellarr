//! Reproducible inputs. Timings exclude fixture setup and verification.
//! Cold means an empty application cache. The OS page cache is not flushed.
use std::hint::black_box;
use std::time::Instant;
use stellarr_cache::{Author, Cache, Change, HistoryPage, Message, Scope, SyncPage};

fn measure<T>(
    case: &str,
    batch: usize,
    mut setup: impl FnMut() -> T,
    mut run: impl FnMut(&mut T, usize),
    check: impl Fn(&T),
) {
    const SAMPLES: usize = 101;
    const WARMUP: usize = 5;
    let mut samples = Vec::new();
    for sample in 0..SAMPLES + WARMUP {
        let mut state = setup();
        let start = Instant::now();
        for i in 0..batch {
            run(black_box(&mut state), i);
        }
        let ns = start.elapsed().as_nanos() as f64 / batch as f64;
        check(&state);
        if sample >= WARMUP {
            samples.push(ns);
        }
    }
    samples.sort_unstable_by(f64::total_cmp);
    let [p50, p95, p99] = [50, 95, 99].map(|p| samples[(SAMPLES * p).div_ceil(100) - 1]);
    if std::env::var_os("STELLARR_JSON").is_some() {
        println!(
            r#"{{"case":"{case}","unit":"ns/op","samples":{SAMPLES},"warmup":{WARMUP},"batch":{batch},"p50":{p50:.2},"p95":{p95:.2},"p99":{p99:.2}}}"#
        );
    } else {
        println!("{case:40} {batch:6} {p50:12.1} {p95:12.1} {p99:12.1}");
    }
}

fn scope() -> Scope {
    Scope {
        origin: "https://chat.example.test".into(),
        user_id: "reader".into(),
        server_id: "server".into(),
        channel_id: "ch-1".into(),
    }
}

fn row(i: usize) -> Message {
    Message {
        id: format!("00000000-0000-0000-0000-{i:012}"),
        channel_id: "ch-1".into(),
        author: Author {
            id: format!("author-{}", i % 37),
            display_name: format!("Member {}", i % 37),
        },
        content: format!(
            "Message {i} • {}",
            "Zażółć gęślą jaźń 🌍 ".repeat(1 + i % 6)
        ),
        created_at: format!(
            "2026-01-02T03:{:02}:{:02}.{:03}Z",
            i / 600,
            i / 10 % 60,
            i % 10 * 100
        ),
        edited_at: None,
        ..Default::default()
    }
}

fn history(start: usize, end: usize) -> HistoryPage {
    HistoryPage {
        messages: (start..end).map(row).collect(),
        next_cursor: (start > 0).then(|| "prev".into()),
        sync_cursor: "10000".into(),
    }
}

fn populated(start: usize) -> Cache {
    let mut c = Cache::new(scope(), 10_000);
    assert!(c.replace(history(start, 10_000)));
    c
}

fn main() {
    if std::env::var_os("STELLARR_JSON").is_none() {
        println!(
            "{:40}  batch          p50          p95          p99",
            "cache (ns/op)"
        );
    }
    for n in [100, 10_000] {
        let json = serde_json::to_vec(&history(0, n)).unwrap();
        measure(
            &format!("decode + replace / {n}"),
            1,
            || Cache::new(scope(), 10_000),
            |c, _| {
                assert!(c.replace(serde_json::from_slice(black_box(&json)).unwrap()));
            },
            |c| assert_eq!(c.len(), n),
        );
    }
    measure(
        "prepend 100 / 9900",
        1,
        || (populated(100), Some(history(0, 100))),
        |(c, page), _| {
            assert!(c.prepend("prev", page.take().unwrap()));
        },
        |(c, _)| assert_eq!(c.len(), 10_000),
    );
    measure(
        "journal 200 / 10000",
        1,
        || {
            let changes = (0..200)
                .map(|i| {
                    let mut m = row(i * 40);
                    m.edited_at = Some("2026-01-03T00:00:00Z".into());
                    let delete = i % 4 == 0;
                    Change {
                        cursor: (10001 + i).to_string(),
                        kind: if delete { "delete" } else { "upsert" }.into(),
                        message_id: m.id.clone(),
                        message: (!delete).then_some(m),
                    }
                })
                .collect();
            (
                populated(0),
                Some(SyncPage {
                    changes,
                    next_cursor: "10200".into(),
                    has_more: false,
                    reset_required: false,
                }),
            )
        },
        |(c, page), _| assert!(c.sync("10000", page.take().unwrap())),
        |(c, _)| {
            assert_eq!(c.len(), 9950);
            assert_eq!(c.sync_cursor(), Some("10200"));
            assert!(c.get(&row(40).id).unwrap().edited_at.is_some());
        },
    );
    let cache = populated(0);
    let items = cache.snapshot();
    measure(
        "lookup / 10000",
        1024,
        || (),
        |_, i| {
            black_box(cache.get(&items[i * 379 % 10000].id).unwrap());
        },
        |_| {},
    );
    measure(
        "snapshot / 10000",
        8,
        || (),
        |_, _| {
            black_box(cache.snapshot());
        },
        |_| {},
    );
    for edit in [false, true] {
        measure(
            if edit {
                "edit / 10000"
            } else {
                "duplicate / 10000"
            },
            256,
            || {
                let events = (0..256)
                    .map(|i| {
                        let mut m = row(i * 37);
                        if edit {
                            m.edited_at = Some("2026-01-03T00:00:00Z".into());
                        }
                        m
                    })
                    .collect::<Vec<_>>();
                (populated(0), events)
            },
            |(c, events), _| assert_eq!(c.upsert(events.pop().unwrap()), edit),
            |(c, _)| assert_eq!(c.len(), 10000),
        );
    }
    let dir = std::env::temp_dir().join(format!("stellarr-bench-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    measure(
        "cold disk miss",
        1,
        || (),
        |_, _| assert!(Cache::load(&dir, scope(), 10000).unwrap().is_empty()),
        |_| {},
    );
    for n in [1000, 10000] {
        let cache = populated(10_000 - n);
        let items = cache.snapshot();
        measure(
            &format!("atomic disk save / {n}"),
            1,
            || (),
            |_, _| cache.save(&dir).unwrap(),
            |_| {},
        );
        measure(
            &format!("warm disk restore / {n}"),
            1,
            || None,
            |c, _| *c = Some(Cache::load(&dir, scope(), n).unwrap()),
            |c| {
                let c = c.as_ref().unwrap();
                assert_eq!(c.len(), n);
                assert_eq!(c.sync_cursor(), Some("10000"));
                assert_eq!(c.snapshot(), items);
            },
        );
    }
    std::fs::remove_dir_all(dir).unwrap();
}
