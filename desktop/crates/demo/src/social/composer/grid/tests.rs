use super::*;

/// The grid over a field in a window `w` wide.
fn place(w: u32) -> Place {
    Place {
        rect: Rect::new(8, 100, (w - 16).min(392), 438),
        window: (w, 700),
        touch: false,
        floats: true,
    }
}
fn open(server: &[&str]) -> EmojiPicker {
    let mut picker = EmojiPicker::default();
    picker.server(server.iter().map(|s| (*s).to_owned()).collect());
    picker.open();
    picker
}
fn grid(picker: &EmojiPicker, at: Place) -> Grid {
    Grid::new(&picker.panel, at)
}
fn rect(g: &Grid, b: &Button) -> Option<Rect> {
    g.buttons.iter().find(|i| i.0 == *b).map(|i| i.1)
}
fn press(picker: &mut EmojiPicker, at: Place, b: &Button) -> Option<String> {
    let r = rect(&grid(picker, at), b).expect("the button is in sight");
    let (x, y) = (r.x + r.width as i32 / 2, r.y + r.height as i32 / 2);
    picker.event(&Event::Move(x, y), at);
    picker.event(&Event::Down, at);
    picker.event(&Event::Up, at)
}

#[test]
fn the_window_sets_the_columns_and_the_tiles_fill_the_list() {
    for (w, cols) in [(320, 5), (359, 5), (360, 6), (559, 6), (560, 9), (1280, 9)] {
        let at = place(w);
        let g = grid(&open(&[":sun:"]), at);
        let row: Vec<_> = g.cells.iter().filter(|c| c.section == 1).collect();
        assert_eq!(row[cols - 1].top, row[0].top, "{w}");
        assert!(row[cols].top > row[0].top, "{w}");
        // A row ends where the padding and the scrollbar's room begin.
        let last = g.rect(row[cols - 1]);
        let side = if w < 360 { 4 } else { 6 };
        let end = at.rect.x + at.rect.width as i32 - BAR as i32 - side;
        assert!(
            (end - 1..=end).contains(&(last.x + last.width as i32)),
            "{w}"
        );
        assert!(last.width.abs_diff(last.height) <= 1, "{w}");
    }
}

/// The rows' tops are fractions, so a baseline taken from a tile's rounded
/// edges is a pixel or two off. These are the web's own.
#[test]
fn emoji_stand_on_the_browsers_baselines() {
    let at = Place {
        rect: Rect::new(808, 261, 392, 438),
        window: (1280, 800),
        ..place(1280)
    };
    let g = grid(&open(&[":sun:"]), at);
    let rows = g.cells.iter().filter(|c| c.section == 1 && c.col == 0);
    let base = |c: &Tile| g.seat(c).line.top(21, 1.) + stellarr_ui::text::baseline(21);
    let rows: Vec<_> = rows.take(5).map(base).collect();
    assert_eq!(rows, [437, 474, 511, 548, 584]);
}
#[test]
fn a_caption_stays_over_its_tiles_and_takes_their_presses() {
    let at = place(1280);
    let mut picker = open(&[]);
    let caption = |picker: &EmojiPicker| {
        let g = grid(picker, at);
        g.head(&g.sections[0]).y - g.body.y
    };
    assert_eq!(caption(&picker), 0);
    picker.event(&Event::Scroll(100), at);
    assert_eq!(caption(&picker), 0);
    let g = grid(&picker, at);
    let under = g.body.y + px(HEAD);
    let mut tiles = g.buttons.iter().filter(|b| matches!(b.0, Button::Item(_)));
    assert!(tiles.all(|b| b.1.y >= under));
    // The next section pushes it out.
    let end = px(g.sections[0].end);
    picker.event(&Event::Scroll(i64::from(end) - 100 - 10), at);
    assert_eq!(caption(&picker), px(g.sections[0].end - HEAD) - (end - 10));
}

#[test]
fn a_scroll_moves_what_it_is_over_by_its_own_distance() {
    // Recents, the server's own and nine more: a rail taller than its room.
    let at = place(1280);
    let mut picker = open(&[":sun:"]);
    picker.recent(&["😀".to_owned()]);
    for delta in [5, 1, 40, -6] {
        let before = grid(&picker, at).offset;
        picker.event(&Event::Scroll(delta), at);
        assert_eq!(i64::from(grid(&picker, at).offset - before), delta);
    }
    let rail = grid(&picker, at).rail;
    let before = grid(&picker, at).offset;
    picker.event(&Event::Move(rail.x + 10, rail.y + 10), at);
    picker.event(&Event::Scroll(9), at);
    let g = grid(&picker, at);
    assert_eq!((g.offset, g.rail_offset), (before, 9));
    // What came under a pointer that stayed is what it now rests on.
    let r = rect(&g, &Button::Item(30)).unwrap();
    picker.event(&Event::Move(r.x + 2, r.y + 2), at);
    picker.event(&Event::Scroll(i64::from(px(g.tile.1 + PX))), at);
    assert!(picker.panel.hover == Some(Button::Item(39)));
}

#[test]
fn a_search_takes_the_categories_room_and_starts_from_the_first_hit() {
    let at = place(1280);
    let mut picker = open(&[":sun:", ":sunset:"]);
    picker.event(&Event::Key(Key::Down), at);
    picker.event(&Event::Key(Key::Right), at);
    let g = grid(&picker, at);
    assert_eq!(g.cursor(&picker.panel), Some(EMOJI.len() + 1));
    picker.event(&Event::Text("sun".into()), at);
    let g = grid(&picker, at);
    assert_eq!((g.rail.width, g.body.x), (0, at.rect.x));
    let category = |b: &Control| matches!(b.0, Button::Category(_));
    assert!(!g.buttons.iter().any(category));
    assert_eq!(g.cursor(&picker.panel), Some(EMOJI.len()));
    assert_eq!(g.sections.len(), 1);
    // Its × brings everything back.
    press(&mut picker, at, &Button::Cancel);
    let g = grid(&picker, at);
    assert_eq!(g.rail.width, 40);
    assert!(rect(&g, &Button::Cancel).is_none());
    // Nothing found: nothing to mark or to pick.
    picker.event(&Event::Text("missing_name".into()), at);
    let g = grid(&picker, at);
    assert!(g.cells.is_empty() && g.cursor(&picker.panel).is_none());
    let ink = Ink {
        tones: Tones::default(),
        veil: PANEL,
        lit: true,
    };
    picker.draw(&mut Surface::new(1280, 700), at, &ink, &Catalog::new());
    assert_eq!(picker.event(&Event::Key(Key::Enter), at), None);
    for _ in 0..3 {
        picker.event(&Event::Tab { reverse: false }, at);
    }
}

#[test]
fn the_arrows_cross_sections_and_leave_for_the_search() {
    let at = place(1280);
    let mut picker = open(&[":sun:", ":leaf:"]);
    let key = |picker: &mut EmojiPicker, k| picker.event(&Event::Key(k), at);
    let marked = |picker: &EmojiPicker| grid(picker, at).cursor(&picker.panel);
    key(&mut picker, Key::Down);
    assert_eq!(marked(&picker), Some(EMOJI.len()));
    // Two of the server's, then on into the smileys.
    key(&mut picker, Key::Down);
    assert_eq!(marked(&picker), Some(7));
    key(&mut picker, Key::Up);
    assert!(!picker.searching());
    key(&mut picker, Key::Up);
    assert!(picker.searching());
    key(&mut picker, Key::Down);
    key(&mut picker, Key::End);
    assert_eq!(marked(&picker), Some(EMOJI.len() - 1));
    // The marked tile is in sight, whole.
    let g = grid(&picker, at);
    let last = g.rect(g.cells.last().unwrap());
    assert!(last.y + last.height as i32 <= g.body.y + g.body.height as i32);
    assert_eq!(
        key(&mut picker, Key::Enter).as_deref(),
        Some(EMOJI.last().unwrap().0)
    );
    // Tab stays in the search.
    picker.open();
    let search = picker.panel.home.focus.clone();
    picker.event(&Event::Tab { reverse: false }, at);
    assert!(picker.panel.home.focus == search);
    picker.panel.home.focus = Some(Button::Category(9));
    // Space on a category goes to it.
    picker.event(&Event::Text(" ".into()), at);
    let g = grid(&picker, at);
    assert_eq!(g.offset, g.max.min(px(g.sections[9].top)));
}

#[test]
fn a_list_read_again_keeps_its_place_and_a_press_on_what_is_still_there() {
    let at = place(414);
    let mut picker = open(&[":sun:", ":leaf:"]);
    press(&mut picker, at, &Button::Category(4));
    let g = grid(&picker, at);
    assert_eq!(g.offset, px(g.sections[4].top));
    picker.server(vec![":sun:".into(), ":leaf:".into()]);
    assert_eq!(grid(&picker, at).offset, g.offset);
    let r = rect(&g, &Button::Category(0)).unwrap();
    picker.event(&Event::Move(r.x + 4, r.y + 4), at);
    picker.event(&Event::Down, at);
    picker.server(vec![":cat:".into(), ":sun:".into()]);
    picker.event(&Event::Up, at);
    assert_eq!(grid(&picker, at).offset, 0);
    // The sun keeps its place, and gives it to the leaf.
    let sun = rect(&grid(&picker, at), &Button::Item(EMOJI.len() + 1)).unwrap();
    for (names, picked) in [
        ([":sun:", ":leaf:"], None),
        ([":leaf:", ":sun:"], Some(":sun:")),
    ] {
        picker.server(vec![":cat:".into(), ":sun:".into()]);
        picker.event(&Event::Move(sun.x + 4, sun.y + 4), at);
        picker.event(&Event::Down, at);
        picker.server(names.map(String::from).to_vec());
        assert_eq!(picker.event(&Event::Up, at).as_deref(), picked, "{names:?}");
    }
    picker.open();
    // A press beside a grid that takes one pick closes it.
    picker.event(&Event::Move(0, 0), at);
    picker.event(&Event::Down, at);
    picker.event(&Event::Up, at);
    assert!(!picker.is_open());
}

#[test]
fn a_phone_held_sideways_has_no_foot() {
    let picker = open(&[]);
    let foot = |w, h, floats| {
        let at = Place {
            window: (w, h),
            floats,
            ..place(700)
        };
        grid(&picker, at).foot.height
    };
    assert_eq!(foot(740, 520, true), 0);
    assert_eq!(foot(740, 521, true), 42);
    assert_eq!(foot(768, 520, true), 42);
    assert_eq!(foot(740, 520, false), 42);
}

#[test]
fn a_grid_finds_words_and_the_servers_own_codes() {
    let at = place(320);
    let mut picker = open(&[":wave:"]);
    let enter = Event::Key(Key::Enter);
    assert_eq!(picker.event(&enter, at).as_deref(), Some(":wave:"));
    assert!(!picker.is_open());
    picker.open();
    picker.event(&Event::Text("uśmiech".into()), at);
    assert_eq!(picker.event(&enter, at).as_deref(), Some("😀"));
    // A word it is known by leads, one of its name comes after.
    picker.open();
    picker.event(&Event::Text("serc".into()), at);
    let hits: Vec<_> = grid(&picker, at).cells.iter().map(|c| c.id).collect();
    let named = |code| EMOJI.iter().position(|e| e.1 == code).unwrap();
    assert_eq!(hits[..2], [named("serduszko_z_rak"), named("serce")]);
    assert!(hits.contains(&named("serca_w_oczach")));
}

#[test]
fn recents_come_first_in_two_rows_and_lead_to_their_own_emoji() {
    let at = place(1280);
    let mut picker = open(&[":sun:"]);
    // A server emoji since deleted drops out; a heart without the emoji
    // presentation mark is still the table's heart.
    let list: Vec<String> = [":sun:", "😀", ":gone:", "❤"].map(String::from).into();
    picker.recent(&list);
    let g = grid(&picker, at);
    assert_eq!((g.sections[0].group, g.sections[0].top), (RECENT, 0));
    let heart = EMOJI.iter().position(|e| e.0 == "❤️").unwrap();
    let shown: Vec<usize> = g.cells[..3].iter().map(|c| g.cell(c.id)).collect();
    assert_eq!(shown, [EMOJI.len(), 0, heart]);
    // The section after it starts the server's own, so nothing repeats
    // inside one section, and each cell is one place.
    assert_eq!(g.sections[1].group, 0);
    let mut ids: Vec<usize> = g.cells.iter().map(|c| c.id).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), g.cells.len());
    // The rail leads with its mark.
    assert_eq!(g.marks[..2], [(RECENT, RECENT_MARK), (0, GROUPS[0])]);
    // Enter takes the first recent, the server's sun.
    assert_eq!(
        picker.event(&Event::Key(Key::Enter), at).as_deref(),
        Some(":sun:")
    );
    // Two full rows at most.
    let many: Vec<String> = EMOJI.iter().take(40).map(|e| e.0.to_owned()).collect();
    picker.recent(&many);
    picker.open();
    let g = grid(&picker, at);
    let server = g.cells.iter().position(|c| c.id == EMOJI.len()).unwrap();
    assert_eq!(server, 18);
    // A search shows only its results, and no recents.
    picker.event(&Event::Text("sun".into()), at);
    let recent = |s: &Section| s.group == RECENT;
    assert!(!grid(&picker, at).sections.iter().any(recent));
    // None yet: no section and no mark.
    let g = grid(&open(&[]), at);
    assert_ne!(g.sections[0].group, RECENT);
    assert_ne!(g.marks[0].0, RECENT);
}

#[test]
fn a_second_press_in_the_search_takes_a_word_and_goes_on_by_words() {
    let at = place(1280);
    let mut picker = open(&[]);
    picker.event(&Event::Text("raz dwa trzy".into()), at);
    let r = rect(&grid(&picker, at), &Button::Input).unwrap();
    let to = |s| Event::Move(r.x + 34 + at.field().width(s) as i32, r.y + 9);
    let mut clicks = crate::editor::Clicks::default();
    let mut tell = |e: Event| {
        clicks.hear(&e, 0);
        picker.input(&e, at, &mut clicks);
        picker.panel.extra.text.selection()
    };
    for e in [to("raz d"), Event::Down, Event::Up] {
        assert!(tell(e).is_empty());
    }
    assert_eq!(tell(Event::Down), 4..7);
    assert_eq!(tell(to("ra")), 0..7);
    tell(Event::Up);
    assert_eq!(tell(to("raz dwa tr")), 0..7);
}

#[test]
fn a_pick_over_a_field_leads_the_recents_and_moves_nothing_in_sight() {
    let at = place(1280);
    let mut picker = open(&[]);
    picker.open_over(EmojiField::Room(0.into()), false);
    picker.event(&Event::Scroll(200), at);
    let old = grid(&picker, at);
    let r = rect(&old, &Button::Item(80)).unwrap();
    assert!(press(&mut picker, at, &Button::Item(80)).is_some());
    let g = grid(&picker, at);
    assert!(picker.is_open() && g.offset > old.offset);
    assert_eq!(g.sections[0].group, RECENT);
    let now = rect(&g, &Button::Item(80)).unwrap();
    assert!(now.x == r.x && now.y.abs_diff(r.y) <= 1);
}

#[test]
#[ignore = "picker layout and command timing"]
fn emoji_grid_bench() {
    let picker = open(&[":sun:"]);
    let ink = Ink {
        tones: Tones::default(),
        veil: PANEL,
        lit: true,
    };
    let icons = Catalog::new();
    for w in [320, 820] {
        let mut s = Surface::recorder(w, 648);
        let mut samples = vec![];
        for i in 0..110 {
            s.reset();
            let start = std::time::Instant::now();
            picker.draw(&mut s, place(w), &ink, &icons);
            std::hint::black_box(s.commands());
            if i >= 10 {
                samples.push(start.elapsed().as_micros())
            }
        }
        samples.sort_unstable();
        println!("picker {w} p50={} p95={} us", samples[49], samples[94]);
    }
}
