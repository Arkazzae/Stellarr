//! The frame path's own cost, without a browser: the helper's copy into a
//! shared slot and the app's copy out of it, per frame. A measurement: run
//! it with optimisation, from `desktop/`:
//! `cargo test --release --locked -p stellarr-engine --test measure -- --ignored --nocapture`.

use std::time::{Duration, Instant};
use stellarr_engine::frames::{Frames, Publisher};
use stellarr_engine::{Picture, Rect};

#[test]
#[ignore = "a measurement; run with optimisation"]
fn the_frame_path_per_frame() {
    let dir = std::env::temp_dir().join(format!("stellarr-engine-measure-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for (width, height) in [(1280u32, 720u32), (2560, 1440)] {
        let app = Frames::create(&dir, width, height).unwrap();
        let mut helper = Publisher::new(Frames::open(app.path().unwrap()).unwrap());
        let source = vec![0x5au8; width as usize * height as usize * 4];
        let mut picture = Picture::default();
        for (label, dirty) in [
            ("full", Rect::new(0, 0, width, height)),
            ("64x64", Rect::new(100, 100, 64, 64)),
        ] {
            let rounds = 240;
            let (mut paint, mut take) = (Duration::ZERO, Duration::ZERO);
            for round in 0..rounds + 20 {
                let started = Instant::now();
                // SAFETY: `source` holds a whole picture of this size.
                let (slot, sent) = unsafe {
                    helper.paint(source.as_ptr(), width as usize * 4, width, height, dirty)
                }
                .unwrap()
                .expect("a free slot");
                let painted = Instant::now();
                picture.apply(&app, slot, width, height, sent).unwrap();
                let taken = Instant::now();
                helper.release(slot);
                // The first rounds warm the caches and send the whole picture once.
                if round >= 20 {
                    paint += painted - started;
                    take += taken - painted;
                }
            }
            let per = |d: Duration| d.as_secs_f64() * 1e6 / rounds as f64;
            eprintln!(
                "MEASURE frame path {width}x{height} {label}: helper copy {:.0} us, app copy {:.0} us per frame; at 60 frames/s {:.1}% + {:.1}% of one core",
                per(paint),
                per(take),
                per(paint) * 60.0 / 1e4,
                per(take) * 60.0 / 1e4
            );
        }
    }
    std::fs::remove_dir_all(dir).unwrap();
}
