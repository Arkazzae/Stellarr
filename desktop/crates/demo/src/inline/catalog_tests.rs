use super::*;
fn catalog() -> Catalog {
    Catalog::from([(
        "cat".into(),
        Arc::new(Icon {
            width: 48,
            height: 48,
            pixels: vec![255; 48 * 48 * 4],
        }),
    )])
}
#[test]
fn emoji_catalog_changes_leave_source_code_and_spoiler_targets_intact() {
    let text =
        "אב :cat: **:cat:** ||:cat:|| [:cat:](https://example.org) \u{60}:cat:\u{60} :unknown:";
    let mut c = tests::scene(800, 600, &[text]);
    c.emoji_images(catalog());
    let row = &c.room().messages[0];
    let Block::Text(p) = &row.rich.as_ref().unwrap().blocks[0] else {
        panic!()
    };
    assert_eq!(p.runs.iter().filter(|r| r.icon.is_some()).count(), 3);
    assert!(p.text.ends_with(":cat: :cat: :unknown:"));
    assert_eq!(row.body, text);
    let hit = |x| row.text_hit(0, 0, 800, Type::default(), (x, 4));
    assert!((0..500).any(|x| matches!(hit(x), Some(Hit::Spoiler(0)))));
    assert!((0..500).any(|x| matches!(hit(x), Some(Hit::Link(_)))));
    c.rooms[0].messages[0].toggle_spoiler(0);
    c.emoji_images(Catalog::new());
    let rich = c.room().messages[0].rich.as_ref().unwrap();
    assert_eq!(rich.revealed, [true]);
    let Block::Text(p) = &rich.blocks[0] else {
        panic!()
    };
    assert!(p.runs.iter().all(|r| r.icon.is_none()));
}
#[test]
#[ignore = "warm emoji transcript command timings"]
fn emoji_bench() {
    for (name, text, icons) in [
        ("empty", "Hello there ".repeat(8), Catalog::new()),
        ("plain", "Hello there ".repeat(8), catalog()),
        ("emoji", ":cat: ".repeat(16), catalog()),
    ] {
        let mut c = tests::scene(800, 600, &[&text]);
        c.emoji_images(icons);
        let row = &c.room().messages[0];
        let mut s = Surface::recorder(800, 200);
        let mut times = vec![];
        for i in 0..220 {
            let start = std::time::Instant::now();
            for _ in 0..16 {
                s.reset();
                row.paint_body(&mut s, 0, 0, 500, Type::default());
                std::hint::black_box(s.commands());
            }
            if i >= 20 {
                times.push(start.elapsed().as_nanos() / 16);
            }
        }
        times.sort_unstable();
        println!("{name} p50={} p95={} ns", times[99], times[189]);
    }
}

#[test]
fn emoji_cells_survive_hard_wrap_and_profile_links_exclude_status() {
    let icons = catalog();
    let mut p = Prose::default();
    p.push("a:cat::cat:b", Style::default(), None);
    p.replace_emoji(&icons, false);
    for column in 0..60 {
        let lines = p.lines(Face::regular(14), column).collect::<Vec<_>>();
        assert_eq!(lines.concat(), p.text);
        assert!(
            lines
                .iter()
                .all(|l| !l.ends_with('—') && !l.starts_with('•'))
        );
    }
    let bio = profile::Profile::new(
        280,
        &icons,
        Some("https://example.org :cat:"),
        Some("[Album](https://example.org) **:cat:**"),
        None,
    );
    assert_eq!(bio.layout(0, 0, None, Some((5, 5))), None);
    assert_eq!(
        bio.layout(0, 0, None, Some((5, 30))).as_deref(),
        Some("https://example.org/")
    );
}
