use super::list::Kind;
use super::*;

fn scene(w: u32, h: u32) -> ChatScene {
    ChatScene::writing(
        w,
        h,
        "Klub Nocny".into(),
        "Ja".into(),
        vec!["ogólny".into(), "wypady".into()],
    )
}
fn hit(id: &str, text: &str) -> Wire {
    let mut m = Wire {
        id: id.into(),
        content: text.into(),
        created_at: "2026-01-03T13:15:00Z".into(),
        ..Wire::default()
    };
    m.author.display_name = "Mira Lis".into();
    m
}
fn pin(id: &str, at: &str) -> Wire {
    Wire {
        pinned_at: Some(at.into()),
        ..hit(id, "Przypięte")
    }
}
fn token(c: &mut ChatScene) -> u64 {
    let Some(Action::Lookup(0, token, _)) = c.take_action() else {
        panic!()
    };
    token
}
fn ids(c: &ChatScene) -> Vec<&str> {
    c.panel.rows.iter().map(|r| r.id.as_str()).collect()
}
fn notices(c: &ChatScene) -> Vec<&'static str> {
    c.panel
        .layout
        .slots
        .iter()
        .filter_map(|s| match s.kind {
            Kind::Notice(text, _) | Kind::Error(text, _) => Some(text),
            _ => None,
        })
        .collect()
}
fn click(c: &mut ChatScene, t: Target) {
    let r = c.panel_target_rect(t).unwrap();
    let (x, y) = (r.x + r.width as i32 / 2, r.y + r.height as i32 / 2);
    c.event(Event::Move(x, y), 0);
    c.event(Event::Down, 0);
    c.event(Event::Up, 0);
}

/// A chosen tab grows by its name, and is the one that was pressed all the
/// same: its words stay away from the field under it.
#[test]
fn a_chosen_tab_says_no_more_until_the_pointer_has_left_it() {
    let mut c = scene(1280, 720);
    c.open_channel_panel(1);
    let mut s = Surface::recorder(1280, 720);
    let mut told = |c: &ChatScene, now| {
        for now in [now, now + 1000] {
            s.frame(now, stellarr_ui::motion::Reduce::Off);
            s.reset();
            c.paint_frame_title(&mut s, c.frame_title());
        }
        !s.commands().is_empty()
    };
    let near = |c: &ChatScene, tab| {
        let r = c.panel_target_rect(Target::Tab(tab)).unwrap();
        (r.x + 5, r.y + r.height as i32 / 2)
    };
    let mut now = 0;
    for tab in [2, 0, 3] {
        let (x, y) = near(&c, tab);
        c.event(Event::Move(x, y), now);
        assert!(told(&c, now), "{tab}");
        let narrow = c.panel_target_rect(Target::Tab(tab)).unwrap();
        c.event(Event::Down, now + 2000);
        c.event(Event::Up, now + 2000);
        assert_eq!(c.panel.tab, tab);
        let wide = c.panel_target_rect(Target::Tab(tab)).unwrap();
        assert!(wide.width > narrow.width && wide.contains(x, y));
        assert!(!told(&c, now + 2000), "{tab}");
        c.event(Event::Move(x - 1, y), now + 4000);
        assert!(!told(&c, now + 4000), "{tab}");
        // The next one speaks, and this one again after it.
        let other = near(&c, 1);
        c.event(Event::Move(other.0, other.1), now + 6000);
        assert!(told(&c, now + 6000), "{tab}");
        let (x, y) = near(&c, tab);
        c.event(Event::Move(x, y), now + 8000);
        assert!(told(&c, now + 8000), "{tab}");
        now += 10_000;
    }
}

#[test]
fn a_press_in_the_panel_closes_the_formatting_bar_beside_it() {
    let mut c = scene(1280, 720);
    c.open_channel_panel(1);
    let mut slots = c.geometry.slots.iter();
    let (_, aa) = *slots.find(|s| s.0 == Control::Format).unwrap();
    let press = |c: &mut ChatScene, x, y| {
        for e in [Event::Move(x, y), Event::Down, Event::Up] {
            c.event(e, 0);
        }
    };
    press(&mut c, aa.x + 4, aa.y + 4);
    assert!(c.shell.format);
    let r = c.panel_rect();
    press(&mut c, r.x + 20, r.y + r.height as i32 - 20);
    assert!(!c.shell.format && c.panel.open);
}

#[test]
fn a_found_message_is_read_from_its_start_and_a_spoiler_stays_hidden() {
    let mut c = scene(1280, 720);
    c.open_channel_panel(0);
    c.event(Event::Text("ŻÓŁĆ".into()), 0);
    c.event(Event::Key(Key::Enter), 0);
    let n = token(&mut c);
    let text = format!("Na\n  początku {} ŻÓŁĆ", "słowo ".repeat(120));
    let rows = [("a", &*text), ("a", &text), ("b", "||ŻÓŁĆ||"), ("c", " ")];
    let rows = rows.map(|(id, text)| hit(id, text)).to_vec();
    c.lookup_result(0, n, ResultView::Rows(rows, None));
    assert_eq!(ids(&c), ["a", "b", "c"]);
    let row = &c.panel.rows[0];
    assert!(row.preview.starts_with("Na początku słowo słowo"));
    assert!(row.stamp.contains("sty"));
    assert!(!c.panel.rows[1].preview.contains("ŻÓŁĆ"));
    assert_eq!(c.panel.rows[2].preview, web!("room.searchAttachment"));
    // Ten over and under, a name of 20.8 px, 3 and three lines of 19.5.
    let slots = &c.panel.layout.slots;
    assert_eq!(slots[0].lines.len(), 3);
    assert_eq!(slots[0].rect, Rect::new(8, 0, 304, 102));
    assert_eq!(slots[1].rect.y, 104);
}

#[test]
fn a_pin_without_words_says_what_it_is() {
    use stellarr_client::chat_ops::Attachment;
    let mut c = scene(1280, 720);
    c.open_channel_panel(1);
    let t = token(&mut c);
    let empty = |id: &str| Wire {
        content: "\n".into(),
        ..pin(id, "2026-01-02T00:00:00Z")
    };
    let mut rows = ["a", "b", "c", "d", "e", "f"].map(empty);
    rows[0].content = "Długi  opis ".repeat(20);
    rows[1].poll = serde_json::from_value(serde_json::json!({
        "question": "Kiedy gramy?", "multiple": false, "voters": 0, "answers": [],
        "endsAt": "2026-01-03T00:00:00Z", "endedAt": null, "mine": null,
    }))
    .ok();
    rows[2].event = Some(Box::new(chat_ops::meeting(
        "Gra",
        "2026-01-03T00:00:00Z",
        None,
    )));
    rows[3].attachments = vec![Attachment::default()];
    rows[5].author.id = "system".into();
    c.lookup_result(0, t, ResultView::Rows(rows.to_vec(), None));
    let says: Vec<_> = c.panel.rows.iter().map(|r| r.preview.as_str()).collect();
    assert!(says[0].starts_with("Długi opis Długi") && says[0].ends_with('…'));
    assert_eq!(says[0].chars().count(), 140);
    assert_eq!(
        says[1..],
        [
            "Kiedy gramy?",
            "Event Gra",
            web!("format.attachmentPreview"),
            web!("room.emptyMessage"),
            web!("room.emptyMessage"),
        ]
    );
    assert_eq!(c.panel.rows[4].author, "Mira Lis");
    assert_eq!(c.panel.rows[5].author, "Klub Nocny");
}

#[test]
fn panel_reflows_at_desktop_width_ignores_stale_requests_and_keeps_drafts() {
    for width in [320, 980, 1279, 1280, 1440] {
        let mut c = scene(width, 720);
        let before = c.geometry.viewport.width;
        c.event(Event::Text("Szkic".into()), 0);
        c.activate(Control::History);
        assert_eq!(
            c.geometry.viewport.width + if width >= 1280 { 320 } else { 0 },
            before
        );
        assert_eq!(c.header_end(), c.geometry.end());
        let r = c.panel_rect();
        assert_eq!((r.y, r.height), (0, 720));
        assert_eq!(r.x + r.width as i32, before as i32 + c.geometry.viewport.x);
        let first = token(&mut c);
        c.panel_activate(Target::Tab(2));
        let media = token(&mut c);
        c.lookup_result(0, first, ResultView::Rows(vec![hit("wrong", "Nie")], None));
        assert!(c.panel.rows.is_empty());
        c.lookup_result(0, media, ResultView::Rows(vec![hit("a", "Tak")], None));
        assert_eq!(c.panel.rows[0].id, "a");
        c.draw(&mut Surface::new(width, 720));
        c.event(Event::Key(Key::Escape), 0);
        assert_eq!(c.geometry.viewport.width, before);
        assert_eq!(c.room().draft.body, "Szkic");
    }
}

#[test]
fn jump_is_id_based_bounded_and_cancelled_when_switching() {
    let mut c = scene(1280, 720);
    c.live.as_mut().unwrap().older = true;
    c.open_channel_panel(1);
    let t = token(&mut c);
    c.lookup_result(
        0,
        t,
        ResultView::Rows(vec![pin("old", "2026-01-04T00:00:00Z")], None),
    );
    c.panel_activate(Target::Row(0));
    for _ in 0..5 {
        let (_, n) = c.next_history_page().unwrap();
        c.lookup_result(0, n, ResultView::Done);
    }
    assert!(c.panel.error.is_some());
    assert!(c.next_history_page().is_none());
    c.panel_activate(Target::Row(0));
    let (_, n) = c.next_history_page().unwrap();
    c.snapshot(
        0,
        [Message {
            raw: None,
            id: "old",
            name: "Jan",
            author_id: "jan",
            created_at: "12:00",
            content: "Dawno temu",
            edited: false,
            own: false,
            reply: None,
            likes: 0,
            liked: false,
        }],
        false,
    );
    c.lookup_result(0, n, ResultView::Done);
    // The docked panel stays beside the transcript, which washes the hit.
    assert!(c.flash(0).is_some() && c.shell.found.is_none());
    assert!(c.panel.open && c.panel.error.is_none());
    c.open_channel_panel(2);
    let old = token(&mut c);
    c.activate(Control::Channel(1));
    c.lookup_result(0, old, ResultView::Rows(vec![hit("wrong", "Nie")], None));
    assert!(c.panel.open);
    assert!(c.panel.rows.is_empty());
}

#[test]
fn jumps_keep_the_docked_panel_open_and_close_the_drawer() {
    for (width, docked) in [(1280, true), (1440, true), (1279, false), (980, false)] {
        let mut c = scene(width, 720);
        c.snapshot(
            0,
            [Message {
                raw: None,
                id: "a",
                name: "Jan",
                author_id: "jan",
                created_at: "12:00",
                content: "Tak",
                edited: false,
                own: false,
                reply: None,
                likes: 0,
                liked: false,
            }],
            false,
        );
        c.open_channel_panel(1);
        let t = token(&mut c);
        c.lookup_result(
            0,
            t,
            ResultView::Rows(vec![pin("a", "2026-01-02T00:00:00Z")], None),
        );
        c.panel_activate(Target::Row(0));
        // As on the web: the docked panel stays beside the transcript, the
        // drawer gets out of the way of the message it found.
        assert!(c.flash(0).is_some());
        assert_eq!(c.panel.open, docked);
        assert!(c.take_action().is_none());
    }
}

#[test]
fn toolbar_reopens_the_last_tab_and_keeps_the_query() {
    let mut c = scene(1280, 720);
    c.activate(Control::History);
    assert!(matches!(
        c.take_action(),
        Some(Action::Lookup(0, _, Some(Op::Pins)))
    ));
    assert!(c.panel_pressed());
    click(&mut c, Target::Tab(0));
    assert!(c.take_action().is_none());
    assert_eq!(notices(&c), [web!("room.searchIndexHint")]);
    c.event(Event::Text("ka".into()), 10);
    assert_eq!(c.search_deadline(), Some(260));
    assert_eq!(notices(&c), [web!("common.loading")]);
    c.activate(Control::History);
    assert!(!c.panel.open && c.search_deadline().is_none());
    c.activate(Control::History);
    assert_eq!((c.panel.tab, c.panel.query.body.as_str()), (0, "ka"));
    assert!(matches!(
        c.take_action(),
        Some(Action::Lookup(
            0,
            _,
            Some(Op::Index {
                kind: "all",
                limit: 50,
                ..
            })
        ))
    ));
    // A thread reader gives way to the panel instead of closing everything.
    c.panel_activate(Target::Tab(3));
    let t = token(&mut c);
    c.open_read_thread(0, "root", false);
    assert!(!c.panel_pressed());
    c.activate(Control::History);
    assert!(c.panel.open && !c.panel.reading());
    assert_eq!(c.panel.tab, 3);
    c.lookup_result(0, t, ResultView::Rows(vec![], None));
    assert!(c.panel.busy, "an answer from before the thread is late");
}

#[test]
fn search_waits_for_two_characters_and_a_pause() {
    let mut c = scene(1280, 720);
    c.open_channel_panel(0);
    c.event(Event::Text("a".into()), 0);
    assert_eq!(c.search_deadline(), None);
    assert_eq!(notices(&c), [web!("room.searchIndexHint")]);
    // One emoji is two UTF-16 units, which the web counts as two characters.
    c.event(Event::Key(Key::Backspace), 0);
    c.event(Event::Text("😀".into()), 50);
    assert_eq!(c.search_deadline(), Some(300));
    c.event(Event::Key(Key::Backspace), 60);
    c.event(Event::Text("ab".into()), 100);
    assert!(c.poll_search(349).is_none());
    let (i, t, op) = c.poll_search(350).unwrap();
    assert!(
        matches!(op, Op::Index { ref query, kind: "all", limit: 50, cursor: None } if query == "ab")
    );
    assert_eq!(i, 0);
    assert!(c.poll_search(400).is_none());
    c.lookup_result(0, t, ResultView::Rows(vec![], None));
    assert_eq!(notices(&c), [web!("room.searchEmpty")]);
    // A failure offers a retry, which asks again at once.
    c.event(Event::Text("c".into()), 500);
    let (_, t, _) = c.poll_search(750).unwrap();
    c.lookup_result(0, t, ResultView::Error("Spróbuj ponownie."));
    assert!(c.panel_targets().contains(&Target::Retry));
    click(&mut c, Target::Retry);
    assert!(matches!(
        c.take_action(),
        Some(Action::Lookup(0, _, Some(Op::Index { .. })))
    ));
    // Older pages append without repeats and show the web button.
    let t = c.panel.token;
    let next = Op::Index {
        query: "abc".into(),
        kind: "all",
        cursor: Some("2".into()),
        limit: 50,
    };
    c.lookup_result(0, t, ResultView::Rows(vec![hit("a", "abc")], Some(next)));
    assert!(c.panel_targets().contains(&Target::More));
    click(&mut c, Target::More);
    let t = token(&mut c);
    assert!(c.panel.busy && c.panel.more);
    c.lookup_result(
        0,
        t,
        ResultView::Rows(vec![hit("a", "abc"), hit("b", "abc")], None),
    );
    assert_eq!(ids(&c), ["a", "b"]);
    assert!(!c.panel_targets().contains(&Target::More));
}

#[test]
fn docked_panel_follows_a_channel_switch_and_cancels_a_pending_search() {
    let mut c = scene(1280, 720);
    c.open_channel_panel(0);
    c.event(Event::Text("gwiazdy".into()), 100);
    assert_eq!(c.search_deadline(), Some(350));
    let pending = c.panel.token;
    c.focus.focused = Some(Control::Channel(1));
    c.activate(Control::Channel(1));
    assert_eq!(c.active, 1);
    assert!(c.panel.open);
    assert_eq!(c.search_deadline(), None);
    assert!(c.poll_search(1000).is_none());
    assert!(matches!(c.take_action(), Some(Action::Select(1))));
    c.lookup_result(
        1,
        pending,
        ResultView::Rows(vec![hit("a", "gwiazdy")], None),
    );
    assert!(c.panel.rows.is_empty());
    // Once the new channel is current the session reads the same tab again.
    assert!(c.panel.catalogue_dirty);
    let Some(Action::Lookup(1, t, Some(Op::Index { query, .. }))) = c.panel.reload(c.active) else {
        panic!()
    };
    assert_eq!(query, "gwiazdy");
    c.lookup_result(1, t, ResultView::Rows(vec![hit("b", "gwiazdy")], None));
    assert_eq!(ids(&c), ["b"]);
    // Below 1280 px the drawer closes with the switch, as on the web.
    let mut c = scene(1000, 720);
    c.open_channel_panel(1);
    c.focus.focused = Some(Control::Channel(1));
    c.activate(Control::Channel(1));
    assert!(!c.panel.open);
}

#[test]
fn a_pinned_message_held_while_the_list_changes_is_the_one_used() {
    use stellarr_client::chat_ops::ThreadChange;
    let mut c = scene(1280, 720);
    c.composer_permissions(vec!["manageMessages".into()]);
    c.open_channel_panel(1);
    let t = token(&mut c);
    let (a, b) = (
        pin("a", "2026-01-02T00:00:00Z"),
        pin("b", "2026-01-03T00:00:00Z"),
    );
    c.lookup_result(0, t, ResultView::Rows(vec![a.clone(), b.clone()], None));
    let r = c.panel_target_rect(Target::Unpin(0)).unwrap();
    let hold = |c: &mut ChatScene| {
        c.event(Event::Move(r.x + 3, r.y + 3), 0);
        c.event(Event::Down, 0);
    };
    // One more is pinned, and is under the pointer now.
    hold(&mut c);
    let Some(Action::Lookup(0, t, _)) = c.panel.reload(0) else {
        panic!()
    };
    let new = pin("c", "2026-01-04T00:00:00Z");
    c.lookup_result(0, t, ResultView::Rows(vec![a, b, new], None));
    c.event(Event::Up, 0);
    assert_eq!((ids(&c), &c.panel.unpin), (vec!["c", "b", "a"], &None));
    // Another one goes from under it.
    hold(&mut c);
    c.thread_changed(0, ThreadChange::Removed("a".into()));
    c.event(Event::Up, 0);
    assert_eq!(c.panel.unpin.as_deref(), Some("c"));
}

#[test]
fn pinned_message_deleted_while_open_leaves_at_once_and_reloads() {
    let mut c = scene(1280, 720);
    c.composer_permissions(vec!["manageMessages".into()]);
    c.open_channel_panel(1);
    let t = token(&mut c);
    c.lookup_result(
        0,
        t,
        ResultView::Rows(
            vec![
                pin("a", "2026-01-02T00:00:00Z"),
                hit("c", "nieprzypięta"),
                pin("b", "2026-01-03T00:00:00Z"),
            ],
            None,
        ),
    );
    assert_eq!(ids(&c), ["b", "a"]);
    c.thread_changed(
        0,
        stellarr_client::chat_ops::ThreadChange::Removed("b".into()),
    );
    assert_eq!(ids(&c), ["a"]);
    assert!(c.panel.catalogue_dirty && !c.panel.busy);
    let Some(Action::Lookup(0, t, Some(Op::Pins))) = c.panel.reload(0) else {
        panic!()
    };
    c.lookup_result(
        0,
        t,
        ResultView::Rows(vec![pin("a", "2026-01-02T00:00:00Z")], None),
    );
    assert_eq!(ids(&c), ["a"]);
    // Its button is larger for a finger and stays beside the words.
    for (coarse, size) in [(true, 44), (false, 32)] {
        c.pointer_coarse(coarse);
        let row = c.panel_target_rect(Target::Row(0)).unwrap();
        let b = c.panel_target_rect(Target::Unpin(0)).unwrap();
        assert_eq!((b.width, b.height), (size, size));
        assert_eq!(b.x + b.width as i32, row.x + row.width as i32 - 4);
        assert!(row.y <= b.y && b.y + b.height as i32 <= row.y + row.height as i32);
    }
    // Unpinning runs the message action; a failure shows the web message.
    assert!(c.panel_targets().contains(&Target::Unpin(0)));
    click(&mut c, Target::Unpin(0));
    assert!(matches!(c.take_action(), Some(Action::Chat(0, Op::Pin(ref id, false))) if id == "a"));
    assert!(c.panel_unpin_result(0, &ResultView::Error("x")));
    assert_eq!(c.panel.pin_error, Some(web!("message.pinFailed")));
    assert_eq!(notices(&c), [web!("message.pinFailed")]);
    click(&mut c, Target::Unpin(0));
    c.take_action();
    assert!(c.panel_unpin_result(0, &ResultView::Done));
    assert!(c.panel.rows.is_empty());
    assert_eq!(notices(&c), [web!("room.noPins")]);
    // Losing the channel closes the panel.
    c.shell.order.retain(|&i| i != 0);
    c.retain_threads();
    assert!(!c.panel.open);
}

#[test]
fn the_search_field_is_one_for_the_cursor_and_the_menu() {
    let mut c = scene(1280, 720);
    c.open_channel_panel(0);
    let r = c.panel_target_rect(Target::Query).unwrap();
    c.event(Event::Move(r.x + 40, r.y + 10), 0);
    assert_eq!(c.cursor(), Cursor::Text);
    c.event(Event::Move(r.x + 40, c.panel_body().y + 200), 0);
    assert_eq!(c.cursor(), Cursor::Default);
    c.event(Event::Move(r.x + 40, r.y + 10), 0);
    c.event(Event::Secondary, 0);
    assert!(c.field_menu.is_open());
}

#[test]
fn a_second_press_in_the_search_takes_a_word_and_goes_on_by_words() {
    let mut c = scene(1280, 720);
    c.open_channel_panel(0);
    click(&mut c, Target::Query);
    c.event(Event::Text("raz dwa trzy".into()), 0);
    let r = c.panel_target_rect(Target::Query).unwrap();
    let to = |words| r.x + 34 + stellarr_ui::text::Face::new(13, 400).width(words) as i32;
    c.event(Event::Move(to("ra"), r.y + 10), 1000);
    for e in [Event::Down, Event::Up, Event::Down] {
        c.event(e, 1000);
    }
    assert_eq!(c.panel.query.selection(), 0..3);
    // It goes on past the field's edge as well.
    c.event(Event::Move(to("raz dw"), r.y - 60), 1000);
    c.event(Event::Up, 1000);
    c.event(Event::Move(to("raz dwa tr"), r.y + 10), 1000);
    assert_eq!(c.panel.query.selection(), 0..7);
}

#[test]
fn media_and_links_include_the_loaded_transcript() {
    let mut c = scene(1280, 720);
    let mut picture = hit("loaded", "zdjęcie https://example.org/a");
    picture.created_at = "2026-01-05T10:00:00Z".into();
    picture.attachments = vec![stellarr_client::chat_ops::Attachment {
        id: "img".into(),
        name: "niebo.png".into(),
        size: 10,
        content_type: "image/png".into(),
        is_voice_message: false,
        preview_url: None,
        ..Default::default()
    }];
    let raw = Arc::new(picture);
    let row = |raw| Message {
        raw: Some(raw),
        id: "loaded",
        name: "Mira Lis",
        author_id: "mira",
        created_at: "2026-01-05 10:00",
        content: "zdjęcie https://example.org/a",
        edited: false,
        own: false,
        reply: None,
        likes: 0,
        liked: false,
    };
    c.snapshot(0, [row(&raw)], false);
    c.open_channel_panel(2);
    let t = token(&mut c);
    let mut old = hit("old", "plik");
    old.attachments = vec![stellarr_client::chat_ops::Attachment {
        id: "doc".into(),
        name: "plan.pdf".into(),
        size: 4096,
        content_type: "application/pdf".into(),
        is_voice_message: false,
        preview_url: None,
        ..Default::default()
    }];
    c.lookup_result(0, t, ResultView::Rows(vec![old], None));
    assert_eq!(c.panel.items.len(), 2);
    assert!(c.panel.items[0].tile());
    let kinds: Vec<_> = c.panel.layout.slots.iter().map(|s| s.kind).collect();
    assert_eq!(kinds, [Kind::Item(0), Kind::Caption, Kind::Item(1)]);
    for (t, cursor) in [
        (Target::Item(0), Cursor::ZoomIn),
        (Target::Item(1), Cursor::Pointer),
        (Target::Tab(0), Cursor::Pointer),
    ] {
        let r = c.panel_target_rect(t).unwrap();
        c.event(Event::Move(r.x + 5, r.y + 5), 0);
        assert_eq!(c.cursor(), cursor, "{t:?}");
    }
    // Opening a picture starts the gallery on it; a deleted message takes
    // its pictures away from the panel and the gallery.
    click(&mut c, Target::Item(0));
    assert!(c.gallery_open());
    // The gallery takes Escape before the panel underneath.
    c.event(Event::Key(Key::Escape), 0);
    assert!(!c.gallery_open() && c.panel.open);
    click(&mut c, Target::Item(0));
    assert!(c.gallery_open());
    c.thread_changed(
        0,
        stellarr_client::chat_ops::ThreadChange::Removed("loaded".into()),
    );
    c.snapshot(0, [], false);
    assert!(!c.gallery_open());
    assert_eq!(c.panel.items.len(), 1);
    c.panel_activate(Target::Tab(3));
    let t = token(&mut c);
    c.lookup_result(0, t, ResultView::Rows(vec![], None));
    assert!(c.panel.items.is_empty());
    assert_eq!(notices(&c), [web!("room.noLinksInChannel")]);
    c.snapshot(0, [row(&raw)], false);
    assert!(
        matches!(&c.panel.items[..], [materials::Item::Link { href, .. }] if href == "https://example.org/a")
    );
    click(&mut c, Target::Item(0));
    let opened = Some(Action::OpenWeb("https://example.org/a".into()));
    assert_eq!(c.take_action(), opened);
}

#[test]
fn a_tiles_picture_is_asked_for_near_the_view_and_drawn() {
    use stellarr_client::{
        chat_ops::Attachment,
        images::{Frame, Picture, Wants},
    };
    let mut c = scene(1280, 720);
    let (wants, _kept) = Wants::new();
    c.picture_wants(wants.clone());
    c.open_channel_panel(2);
    let t = token(&mut c);
    let file = |id: &str, kind: &str| Attachment {
        id: id.into(),
        name: id.into(),
        content_type: kind.into(),
        ..Default::default()
    };
    // Messages the room has not loaded: sixty pictures, and before them two
    // videos, one with a poster.
    let mut old = hit("old", "");
    old.attachments = (0..60)
        .map(|n| file(&format!("p{n}"), "image/png"))
        .collect();
    let blur = "KaVyTs7u4u7u7u7u7O7u8t48S7u81i7S7u4=";
    old.attachments[0].placeholder = Some(blur.into());
    let mut films = hit("films", "");
    films.created_at = "2026-01-04T10:00:00Z".into();
    films.attachments = vec![
        Attachment {
            poster_url: Some("/assets/v/poster".into()),
            ..file("v", "video/mp4")
        },
        Attachment {
            preview_url: Some("/assets/w/preview".into()),
            ..file("w", "video/mp4")
        },
    ];
    c.lookup_result(0, t, ResultView::Rows(vec![old, films], None));
    c.tick(1);
    let asked = wants.list();
    let first = ["/assets/w/preview", "/assets/v/poster", "/assets/p0"];
    assert_eq!(asked[..3], first);
    let has = |list: &[String], path: &str| list.iter().any(|p| p == path);
    assert!(!has(&asked, "/assets/p59"));

    let tile = c.panel_target_rect(Target::Item(2)).unwrap();
    let under = c.panel_target_rect(Target::Item(5)).unwrap();
    let middle = |c: &ChatScene, tile: Rect| {
        let mut s = Surface::new(1280, 720);
        c.draw(&mut s);
        let at = 4 * ((tile.y as usize + 40) * 1280 + tile.x as usize + 40);
        s.pixels()[at..at + 4].to_vec()
    };
    // Its blurred stand-in, and the ground of one that has none.
    let blurred = middle(&c, tile);
    assert_ne!(blurred, middle(&c, under));
    let picture = Picture {
        frames: vec![Frame {
            width: 8,
            height: 8,
            rgba: vec![200; 256],
            delay_ms: 0,
        }],
        ..Default::default()
    };
    c.still("/assets/p0".into(), Some(picture));
    c.tick(2);
    assert!(middle(&c, tile) != blurred && !has(&wants.list(), "/assets/p0"));
    // The poster of a video the room has too came with its message.
    let film = c.panel_target_rect(Target::Item(1)).unwrap();
    let bare = middle(&c, film);
    c.image("/assets/v/poster".into(), 8, 8, vec![200; 256]);
    c.tick(2);
    assert!(middle(&c, film) != bare && !has(&wants.list(), "/assets/v/poster"));

    // The scrollbar takes 8 px from the tiles, and its thumb drags them.
    let over = tile.x + tile.width as i32 - (c.panel_body().x + c.panel_body().width as i32);
    assert_eq!(over, -12 - 8);
    let track = c.panel_body();
    let (x, y) = (track.x + track.width as i32 - 4, track.y + 4);
    c.event(Event::Move(x, y), 2);
    assert_eq!(c.panel_hover(), None);
    c.event(Event::Down, 2);
    c.event(Event::Move(x - 200, y + 9999), 2);
    assert_eq!(c.panel.scroll, c.panel.layout.height - track.height);
    c.event(Event::Up, 2);
    c.event(Event::Move(x, y), 2);
    assert_eq!(c.panel.scroll, c.panel.layout.height - track.height);
    c.tick(3);
    let asked = wants.list();
    assert!(has(&asked, "/assets/p59") && !has(&asked, "/assets/p1"));
    c.close_channel_panel();
    c.tick(4);
    assert!(wants.list().is_empty());
}

#[test]
fn a_links_picture_is_asked_for_near_the_view_and_drawn() {
    use stellarr_client::{
        chat_ops::Embed,
        images::{Frame, Picture, Wants},
    };
    let mut c = scene(1280, 720);
    let (wants, _kept) = Wants::new();
    c.picture_wants(wants.clone());
    // The tab opens before the room's messages are read.
    c.open_channel_panel(3);
    let t = token(&mut c);
    c.tick(1);
    assert!(wants.list().is_empty());
    let link = |n: usize| Embed {
        url: format!("https://example.org/{n}"),
        domain: "example.org".into(),
        title: Some(format!("Strona {n}")),
        thumbnail_url: (n > 0).then(|| format!("/assets/t{n}")),
        ..Default::default()
    };
    let mut newest = hit("loaded", "");
    newest.created_at = "2026-01-05T10:00:00Z".into();
    // The last one of a message comes first: 2, 1, and 0 without a picture.
    newest.embeds = (0..3).map(link).collect();
    let raw = Arc::new(newest);
    let row = Message {
        raw: Some(&raw),
        id: "loaded",
        name: "Mira Lis",
        author_id: "mira",
        created_at: "2026-01-05 10:00",
        content: "",
        edited: false,
        own: false,
        reply: None,
        likes: 0,
        liked: false,
    };
    c.snapshot(0, [row], false);
    c.tick(2);
    let has = |path: &str| wants.list().iter().any(|p| p == path);
    assert!(has("/assets/t1") && has("/assets/t2"));

    // Links of messages the room has not loaded, down to some out of view.
    let mut old = hit("old", "");
    old.embeds = (3..43).rev().map(link).collect();
    c.lookup_result(0, t, ResultView::Rows(vec![old], None));
    c.tick(3);
    assert!(has("/assets/t3") && has("/assets/t10") && !has("/assets/t42"));

    // The rows are 67.15 px and their squares stand in the middle, as the
    // browser rounds it.
    let slots = c.panel.layout.slots.iter().take(5);
    let tops: Vec<_> = slots.map(|s| s.rect.y + s.mark.1).collect();
    assert_eq!(tops, [27, 96, 165, 234, 303]);
    let square = |c: &ChatScene, i: usize| {
        let mut s = Surface::new(1280, 720);
        c.draw(&mut s);
        let r = c.panel_target_rect(Target::Item(i)).unwrap();
        let mark = c.panel.layout.slots[i].mark;
        let (x, y) = ((r.x + mark.0) as usize, (r.y + mark.1) as usize);
        let line = |y: usize| &s.pixels()[4 * (y * 1280 + x)..][..4 * 38];
        (y..y + 38).flat_map(line).copied().collect::<Vec<u8>>()
    };
    let bare = square(&c, 3);
    assert_ne!(bare, square(&c, 2), "a link without a picture has a sign");
    let picture = || Picture {
        frames: vec![Frame {
            width: 8,
            height: 8,
            rgba: vec![200; 256],
            delay_ms: 0,
        }],
        ..Default::default()
    };
    // One of a message the room has, and one of the list's own.
    for (i, path) in [(1, "/assets/t1"), (3, "/assets/t3")] {
        c.still(path.into(), Some(picture()));
        c.tick(4);
        assert!(square(&c, i) != bare && !has(path), "{path}");
    }
    // The server does not give this one: a sign of its own says so.
    c.still("/assets/t4".into(), None);
    c.tick(5);
    assert!(!has("/assets/t4") && square(&c, 5) == bare);
    assert!(square(&c, 4) != bare && square(&c, 4) != square(&c, 2));
    c.close_channel_panel();
    c.tick(6);
    assert!(!has("/assets/t10"));
}

#[test]
fn keyboard_walks_tabs_controls_and_results() {
    let mut c = scene(1280, 720);
    c.open_channel_panel(1);
    let t = token(&mut c);
    c.lookup_result(
        0,
        t,
        ResultView::Rows(
            vec![
                pin("a", "2026-01-02T00:00:00Z"),
                pin("b", "2026-01-01T00:00:00Z"),
            ],
            None,
        ),
    );
    assert_eq!(c.panel.focus, Some(Target::Tab(1)));
    c.event(Event::Key(Key::Right), 0);
    assert_eq!((c.panel.tab, c.panel.focus), (2, Some(Target::Tab(2))));
    token(&mut c);
    c.event(Event::Key(Key::Home), 0);
    assert_eq!((c.panel.tab, c.panel.focus), (0, Some(Target::Tab(0))));
    c.event(Event::Key(Key::Left), 0);
    assert_eq!(c.panel.tab, 3);
    token(&mut c);
    c.event(Event::Key(Key::Home), 0);
    c.event(Event::Key(Key::End), 0);
    assert_eq!((c.panel.tab, c.panel.focus), (3, Some(Target::Tab(3))));
    token(&mut c);
    // Nothing answers where the strip has no tab.
    let last = c.tab_rects().0[TABS - 1];
    let past = last.x + last.width as i32 + 16;
    assert_eq!(c.panel_target_at(past, last.y + 8), None);
    c.event(Event::Key(Key::Right), 0);
    c.event(Event::Key(Key::Right), 0);
    let t = token(&mut c);
    c.lookup_result(
        0,
        t,
        ResultView::Rows(
            vec![
                pin("a", "2026-01-02T00:00:00Z"),
                pin("b", "2026-01-01T00:00:00Z"),
            ],
            None,
        ),
    );
    c.event(Event::Key(Key::Down), 0);
    assert_eq!(c.panel.focus, Some(Target::Row(0)));
    c.event(Event::Key(Key::Down), 0);
    assert_eq!(c.panel.focus, Some(Target::Row(1)));
    c.event(Event::Key(Key::Down), 0);
    assert_eq!(c.panel.focus, Some(Target::Row(1)));
    // Tab moves nothing here and asks for no frame.
    for reverse in [false, true] {
        assert!(!c.event(Event::Tab { reverse }, 0));
        assert_eq!(c.panel.focus, Some(Target::Row(1)));
    }
    c.event(Event::Key(Key::Up), 0);
    c.event(Event::Key(Key::Up), 0);
    assert_eq!(c.panel.focus, Some(Target::Tab(1)));
    // Typing never reaches the composer while the panel has the keyboard.
    c.event(Event::Text("x".into()), 0);
    assert!(c.room().draft.body.is_empty());
    c.event(Event::Key(Key::Down), 0);
    c.event(Event::Key(Key::Enter), 0);
    assert!(c.panel.error.is_some() || c.next_history_page().is_some());
    c.event(Event::Key(Key::Escape), 0);
    assert!(!c.panel.open);
}

#[test]
fn screen_reader_reads_the_panel_and_moves_its_focus() {
    use crate::accessibility::Snapshot;
    use accesskit::{Role, Toggled};
    let mut c = scene(1280, 720);
    c.composer_permissions(vec!["manageMessages".into()]);
    let raw = Arc::new(hit("r", "Dzień dobry"));
    let row = Message {
        raw: Some(&raw),
        id: "r",
        name: "Mira Lis",
        author_id: "mira",
        created_at: "2026-01-03 13:15",
        content: "Dzień dobry",
        edited: false,
        own: false,
        reply: None,
        likes: 0,
        liked: false,
    };
    c.snapshot(0, [row], false);
    c.open_channel_panel(1);
    let t = token(&mut c);
    c.lookup_result(
        0,
        t,
        ResultView::Rows(vec![pin("a", "2026-01-02T00:00:00Z")], None),
    );
    let tree = Snapshot::new(1., None, Some(&c));
    let labelled = |tree: &Snapshot, label: &str| {
        tree.items
            .iter()
            .position(|i| i.node.label() == Some(label))
    };
    let tabs: Vec<_> = tree
        .items
        .iter()
        .filter(|i| i.node.role() == Role::Tab)
        .collect();
    assert_eq!(tabs.len(), 4);
    assert!(tabs[1].node.is_selected() == Some(true) && tabs[1].focused);
    assert_eq!(tree.items.iter().filter(|i| i.focused).count(), 1);
    // The docked panel leaves the room readable beside it.
    assert!(tree.items.iter().any(|i| i.node.role() == Role::Label));
    let toggle = &tree.items[labelled(&tree, web!("room.channelPanel")).unwrap()];
    assert_eq!(toggle.node.toggled(), Some(Toggled::True));
    assert!(labelled(&tree, web!("room.closePanel")).is_some());
    assert!(labelled(&tree, "Odepnij wiadomość od Mira Lis").is_some());
    let row = tree
        .items
        .iter()
        .find(|i| i.node.label().is_some_and(|l| l.starts_with("Mira Lis, ")))
        .unwrap();
    assert!(row.node.label().unwrap().ends_with(": Przypięte"));
    // A reader click focuses a tab and Enter switches to it.
    let media = &tree.items[labelled(&tree, web!("room.tabMedia")).unwrap()];
    assert!(media.focus(None, Some(&mut c)));
    c.event(Event::Key(Key::Enter), 0);
    assert_eq!(c.panel.tab, 2);
    token(&mut c);
    // Focusing a room control hands the keyboard back to the shell.
    let tree = Snapshot::new(1., None, Some(&c));
    let input = tree
        .items
        .iter()
        .find(|i| i.node.role() == Role::MultilineTextInput)
        .unwrap();
    assert!(input.focus(None, Some(&mut c)));
    assert!(!c.panel_has_focus());
    c.event(Event::Text("x".into()), 0);
    assert_eq!(c.room().draft.body, "x");
    // With the composer holding the keyboard, Escape keeps the reply and the
    // field, as the web's composer does, and leaves the docked panel open.
    c.rooms[0].mode = Some(Mode::Reply("r".into(), "Dzień dobry".into()));
    c.event(Event::Key(Key::Escape), 0);
    assert!(matches!(c.room().mode, Some(Mode::Reply(..))) && c.panel.open);
    assert_eq!(c.focus.focused, Some(Control::Input));
    // Escape from the panel returns the keyboard to the header toggle.
    assert!(c.focus_panel(Target::Tab(2)));
    c.event(Event::Key(Key::Escape), 0);
    assert!(!c.panel.open);
    assert_eq!(c.focus.focused, Some(Control::History));
    // Below 1280 px it lies over the room, which is read beside it until the
    // panel hides it whole.
    for (w, room) in [(1000, true), (320, false)] {
        c.resize(w, 720);
        if !c.panel.open {
            c.open_channel_panel(1);
        }
        let tree = Snapshot::new(1., None, Some(&c));
        let count = |role| tree.items.iter().filter(|i| i.node.role() == role).count();
        assert_eq!(count(Role::MultilineTextInput), usize::from(room), "{w}");
        assert_eq!(count(Role::Tab), TABS, "{w}");
    }
}

#[test]
fn a_reader_gets_to_the_results_scrolled_out_of_view() {
    use crate::accessibility::Target as Node;
    let mut c = scene(1280, 720);
    c.open_channel_panel(1);
    let t = token(&mut c);
    let pins = (0..30).map(|i| pin(&format!("p{i}"), "2026-01-02T00:00:00Z"));
    c.lookup_result(0, t, ResultView::Rows(pins.collect(), None));
    let rows = |t: &Node| matches!(t, Node::Panel(Target::Row(_)));
    for back in [false, true] {
        c.panel.focus = None;
        let names = crate::accessibility::read_through(&mut c, back, rows);
        assert_eq!(names.len(), 30);
    }
}

#[test]
fn a_reader_hears_the_panels_cards_as_they_are_drawn() {
    use crate::accessibility::Snapshot;
    let labels = |c: &ChatScene| -> Vec<String> {
        Snapshot::new(1., None, Some(c))
            .items
            .iter()
            .filter_map(|i| i.node.label().map(str::to_owned))
            .collect()
    };
    let mut c = scene(1280, 720);
    c.open_channel_panel(1);
    let t = token(&mut c);
    let mut pins: Vec<Wire> = ["||CANARY||", "token na https://example.test/x"]
        .iter()
        .enumerate()
        .map(|(i, text)| Wire {
            content: (*text).into(),
            ..pin(&format!("p{i}"), &format!("2026-01-0{}T00:00:00Z", 9 - i))
        })
        .collect();
    pins[1].author.display_name = "a@b.example".into();
    c.lookup_result(0, t, ResultView::Rows(pins, None));
    let said = labels(&c);
    // The card covers a spoiler by saying there is one.
    assert!(said.iter().all(|l| !l.contains("CANARY")), "{said:?}");
    assert!(said.iter().any(|l| l.ends_with(": Wiadomość ze spoilerem")));
    assert!(said.iter().any(
        |l| l.starts_with("a@b.example, ") && l.ends_with(": token na https://example.test/x")
    ));
    c.panel_activate(Target::Tab(3));
    let t = token(&mut c);
    let link = hit("l", "https://example.test/x");
    c.lookup_result(0, t, ResultView::Rows(vec![link], None));
    let said = labels(&c);
    assert!(said.iter().any(|l| l.contains("example.test")), "{said:?}");
}

#[test]
fn what_the_pointer_is_on_lights_and_goes_out_in_90_ms() {
    use stellarr_ui::motion::Reduce;
    let mut c = scene(1440, 900);
    c.composer_permissions(vec!["manageMessages".into()]);
    c.open_channel_panel(1);
    let t = token(&mut c);
    let rows = ["2026-01-03T00:00:00Z", "2026-01-02T00:00:00Z"];
    let rows = rows.map(|at| pin(at, at)).to_vec();
    c.lookup_result(0, t, ResultView::Rows(rows, None));
    let mut s = Surface::new(1440, 900);
    let mut draw = |c: &ChatScene, now| {
        s.frame(now, Reduce::Off);
        c.paint_channel_panel(&mut s);
        (s.pixels().to_vec(), s.next_frame().is_some())
    };
    let beside = c.panel_rect().x - 20;
    let parts = [
        Target::Tab(2),
        Target::Close,
        Target::Row(0),
        Target::Unpin(1),
    ];
    for (part, now) in parts.into_iter().zip([1000, 2000, 3000, 4000]) {
        let r = c.panel_target_rect(part).unwrap();
        let (rest, _) = draw(&c, now);
        c.event(Event::Move(r.x + 2, r.y + 2), now);
        assert!(draw(&c, now) == (rest.clone(), true), "{part:?} starts");
        let (half, moving) = draw(&c, now + 45);
        assert!(moving && half != rest, "{part:?} on its way");
        let (lit, moving) = draw(&c, now + 90);
        assert!(!moving && lit != half, "{part:?} lit");
        // Leaving the panel has it drawn again.
        assert!(c.event(Event::Move(beside, 300), now), "{part:?} left");
        assert!(draw(&c, now + 200) == (lit, true), "{part:?} turns back");
        assert!(draw(&c, now + 290) == (rest, false), "{part:?} is out");
    }
}

#[test]
fn tab_strip_fits_narrow_and_touch_layouts() {
    for (w, coarse) in [
        (320, false),
        (320, true),
        (680, true),
        (1280, false),
        (1440, true),
    ] {
        let mut c = scene(w, 720);
        c.pointer_coarse(coarse);
        for tab in 0..TABS {
            c.open_channel_panel(tab);
            c.take_action();
            let (rects, labelled) = c.tab_rects();
            let close = c.close_rect();
            let last = rects[TABS - 1];
            assert!(last.x + last.width as i32 <= close.x, "{w} {coarse} {tab}");
            let size = if coarse { 44 } else { 32 };
            assert_eq!((close.width, close.height), (size, size));
            assert!(
                rects
                    .iter()
                    .all(|r| r.height == if coarse { 44 } else { 30 })
            );
            if !coarse {
                assert!(labelled, "{w} {tab}");
            }
            assert_eq!(c.query_rect().height, if w < 768 { 44 } else { 36 });
        }
    }
}

#[test]
#[ignore = "writes synthetic panel previews to STELLARR_PREVIEW_DIR"]
fn preview_panel() {
    for (w, h) in [(320, 640), (680, 680), (1280, 800), (1440, 900)] {
        for tab in 0..4 {
            let mut c = scene(w, h);
            c.composer_permissions(vec!["manageMessages".into()]);
            c.rooms[0].messages = fixture::messages(1, 10);
            let heights = c.rooms[0]
                .messages
                .iter()
                .map(|r| r.height(c.geometry.column(), c.appearance.style))
                .collect::<Vec<_>>();
            c.rooms[0].timeline = Timeline::new(&heights, c.geometry.viewport.height);
            c.open_channel_panel(tab);
            if tab == 0 {
                c.event(Event::Text("spacer".into()), 0);
                c.event(Event::Key(Key::Enter), 0);
            }
            let t = token(&mut c);
            let mut rows = vec![
                pin("a", "2026-01-03T20:00:00Z"),
                pin("b", "2026-01-02T20:00:00Z"),
            ];
            rows[0].content = "W końcu widać gwiazdy! Kto idzie dziś na nocny spacer? Zbiórka przy bramie o 20:30, potem spacer do obserwatorium.".into();
            rows[1].content =
                "Spotkajmy się o 20:30, potem spacer. https://example.org/mapa".into();
            rows[1].attachments = vec![
                stellarr_client::chat_ops::Attachment {
                    id: "trasa".into(),
                    name: "trasa.gpx".into(),
                    size: 18_432,
                    content_type: "application/gpx+xml".into(),
                    is_voice_message: false,
                    preview_url: None,
                    ..Default::default()
                },
                stellarr_client::chat_ops::Attachment {
                    id: "niebo".into(),
                    name: "niebo.jpg".into(),
                    size: 1_300_000,
                    content_type: "image/jpeg".into(),
                    is_voice_message: false,
                    preview_url: None,
                    ..Default::default()
                },
            ];
            rows[1].integration = Some(stellarr_client::chat_ops::integration::Marker {
                kind: stellarr_client::chat_ops::integration::Integration::Bot,
                invoker: None,
                command: None,
            });
            let next = (tab != 1).then(|| Op::Index {
                query: String::new(),
                kind: "all",
                cursor: Some("x".into()),
                limit: 50,
            });
            c.lookup_result(0, t, ResultView::Rows(rows, next));
            c.panel.pointer = c
                .panel_target_rect(Target::Row(0))
                .map(|r| (r.x + 20, r.y + 10));
            let mut surface = Surface::new(w, h);
            c.draw(&mut surface);
            room_header::preview(&surface, &format!("panel-{tab}-{w}"));
        }
    }
}

/// The media tab over a message the room has not loaded, with `files`.
fn media_of(w: u32, h: u32, files: Vec<stellarr_client::chat_ops::Attachment>) -> ChatScene {
    let mut c = scene(w, h);
    c.open_channel_panel(2);
    let t = token(&mut c);
    let mut m = hit("old", "");
    m.attachments = files;
    c.lookup_result(0, t, ResultView::Rows(vec![m], None));
    c
}
fn media_file(id: &str, kind: &str, voice: bool) -> stellarr_client::chat_ops::Attachment {
    stellarr_client::chat_ops::Attachment {
        id: id.into(),
        name: format!("{id}.bin"),
        size: 48_000,
        content_type: kind.into(),
        is_voice_message: voice,
        duration_seconds: Some(stellarr_client::chat_ops::Seconds(20.)),
        ..Default::default()
    }
}
fn arrived(c: &mut ChatScene, id: &str, source: stellarr_client::media::Source) {
    let fetched = stellarr_client::media::Fetched {
        attachment: id.into(),
        result: Some(Ok(source)),
    };
    c.chat_result(0, ResultView::Media(fetched));
}

#[test]
fn a_recording_plays_in_the_media_tab() {
    use crate::chat_ops::{
        ClipPart,
        clip_tests::{held, player, wave},
    };
    use stellarr_client::{images::Wants, media::Source};
    let song = media_file("s", "audio/wav", false);
    let note = media_file("n", "audio/wav", true);
    let mut c = media_of(1280, 720, vec![note, song]);
    held(&mut c);
    // The web's cards of 102 and 95 px, 6 px over them and 29.6 under.
    let tall: Vec<_> = (c.panel.layout.slots.iter())
        .filter(|s| matches!(s.kind, Kind::Item(_)))
        .map(|s| s.rect.height)
        .collect();
    assert_eq!(tall, [137, 131]);
    let sound = |part| Target::Sound(0, part);
    // Its shape is asked for as it comes into view.
    let (wants, _kept) = Wants::new();
    c.sound_wants(wants.clone());
    c.tick(1);
    assert_eq!(wants.list(), ["s", "n"]);
    click(&mut c, sound(ClipPart::Play));
    let asked = c.take_action();
    assert!(
        matches!(&asked, Some(Action::Chat(0, Op::Play(m, f))) if m == "old" && f == "s"),
        "{asked:?}"
    );
    arrived(&mut c, "s", Source::Sound(wave(20.)));
    assert!(player(&c, "s").unwrap().playing);
    c.tick(300);
    assert!(player(&c, "s").is_some_and(|p| p.playing), "still listed");
    // The place follows the pointer, and the file goes there once let go.
    let track = c.panel_target_rect(sound(ClipPart::Seek)).unwrap();
    let y = track.y + 5;
    c.event(Event::Move(track.x + 1, y), 0);
    c.event(Event::Down, 0);
    c.event(Event::Move(track.x + track.width as i32 / 2, y), 0);
    c.event(Event::Up, 0);
    let at = player(&c, "s").unwrap().position;
    assert!((9. ..11.).contains(&at), "{at}");
    // The keys of the web's sliders.
    c.panel.focus = Some(sound(ClipPart::Seek));
    c.event(Event::Key(Key::Home), 0);
    assert!(player(&c, "s").unwrap().position < 0.5);
    // The player's own order, and Tab moves nothing in it.
    c.event(Event::Tab { reverse: false }, 0);
    assert_eq!(c.panel.focus, Some(sound(ClipPart::Seek)));
    let order = c.panel_targets();
    let at = order.iter().position(|t| *t == sound(ClipPart::Seek));
    let order = &order[at.unwrap() + 1..];
    let parts = [ClipPart::Mute, ClipPart::Volume, ClipPart::Download];
    assert_eq!(order[..3], parts.map(sound));
    assert_eq!(order[3], Target::Sound(1, ClipPart::Play));
    c.panel.focus = Some(sound(ClipPart::Mute));
    c.event(Event::Text(" ".into()), 0);
    assert_eq!(player(&c, "s").unwrap().volume(), 0.);
    // A note's download is the link under its card.
    click(&mut c, Target::Sound(1, ClipPart::Download));
    assert!(matches!(c.take_action(), Some(Action::Chat(0, Op::Download(_, f))) if f == "n"));
    let tree = crate::accessibility::Snapshot::new(1., None, Some(&c));
    let labels: Vec<_> = tree.items.iter().filter_map(|i| i.node.label()).collect();
    assert!(labels.contains(&"Odtwórz wiadomość głosową"), "{labels:?}");
    // What plays there stops with the list.
    c.panel_activate(Target::Tab(3));
    c.tick(600);
    assert!(player(&c, "s").is_none());
}

#[test]
fn a_video_of_the_media_tab_plays_on_a_page_of_its_own() {
    use crate::chat_ops::{ClipPart, clip_tests::player};
    let film = stellarr_client::chat_ops::Attachment {
        name: "wycieczka.mp4".into(),
        width: Some(1280),
        height: Some(720),
        ..media_file("v", "video/mp4", false)
    };
    let mut c = media_of(1280, 720, vec![film]);
    let mut s = Surface::new(1280, 720);
    click(&mut c, Target::Item(0));
    assert!(c.gallery_open() && !c.clip_fullscreen());
    // It plays at once.
    assert!(matches!(c.take_action(), Some(Action::Chat(0, Op::Play(_, f))) if f == "v"));
    c.draw(&mut s);
    let parts = c.clip_screen_parts();
    let place = |which: ClipPart| parts.iter().find(|(p, _)| *p == which).unwrap().1;
    let stage = place(ClipPart::Surface);
    // The bar, and 24 px under it: 640 px left for a picture at 16:9.
    assert_eq!((stage.y, stage.height, stage.width), (56, 640, 1138));
    let labels = |c: &ChatScene| -> Vec<String> {
        let tree = crate::accessibility::Snapshot::new(1., None, Some(c));
        let labels = tree.items.iter().filter_map(|i| i.node.label());
        labels.map(str::to_owned).collect()
    };
    let read = labels(&c);
    for word in ["wycieczka.mp4", "Odtwórz wycieczka.mp4"] {
        assert!(read.iter().any(|l| l == word), "{word} in {read:?}");
    }
    // A reader goes to the bar's buttons and to the player's.
    let go = |c: &mut ChatScene, k| {
        use crate::accessibility::{Snapshot, Target};
        let tree = Snapshot::new(1., None, Some(c));
        let mut items = tree.items.iter();
        let item = items.find(|i| *i.target() == Target::Viewer(k)).unwrap();
        assert!(item.focus(None, Some(c)));
        c.clip_page().unwrap().focus
    };
    assert_eq!(go(&mut c, 2), Some(ClipPart::Surface));
    assert_eq!(go(&mut c, 0), None);
    // Its button fills the window, and Escape comes back to the page.
    let press = |c: &mut ChatScene, r: Rect| {
        c.event(Event::Move(r.x + 5, r.y + 5), 0);
        c.event(Event::Down, 0);
        c.event(Event::Up, 0);
    };
    press(&mut c, place(ClipPart::Full));
    assert!(c.clip_fullscreen() && c.gallery_open());
    c.draw(&mut s);
    assert_eq!(c.clip_screen_parts()[0].1, Rect::new(0, 0, 1280, 720));
    c.event(Event::Key(Key::Escape), 0);
    assert!(!c.clip_fullscreen() && c.gallery_open());
    assert_eq!(c.clip_page().unwrap().focus, Some(ClipPart::Full));
    // Beside the picture a press does nothing; the margin closes the page,
    // and a video still on its way goes with it.
    press(&mut c, Rect::new(30, 300, 10, 10));
    assert!(c.gallery_open());
    c.tick(100);
    assert!(player(&c, "v").is_some_and(|p| p.loading));
    press(&mut c, Rect::new(2, 300, 10, 10));
    assert!(!c.gallery_open() && c.panel.open);
    c.tick(200);
    assert!(player(&c, "v").is_none());
}

#[test]
fn a_deleted_message_takes_its_video_off_the_page() {
    let mut c = media_of(1280, 720, vec![media_file("v", "video/mp4", false)]);
    click(&mut c, Target::Item(0));
    assert!(c.gallery_open());
    let removed = stellarr_client::chat_ops::ThreadChange::Removed("old".into());
    c.thread_changed(0, removed);
    assert!(!c.gallery_open() && c.panel.items.is_empty());
}
