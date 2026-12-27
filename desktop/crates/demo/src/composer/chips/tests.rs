use super::*;
use crate::accessibility::{Snapshot, Target};
use std::path::PathBuf;

fn scene(w: u32, h: u32) -> ChatScene {
    ChatScene::writing(
        w,
        h,
        "Home".into(),
        "Me".into(),
        vec!["general".into(), "other".into()],
    )
}

/// Drops `names` on the channel and returns the chips' ids, in order.
fn drop_files(scene: &mut ChatScene, names: &[&str]) -> Vec<u64> {
    for name in names {
        scene.event(Event::Drop(PathBuf::from(name)), 0);
    }
    scene
        .take_uploads()
        .into_iter()
        .filter_map(|(_, op)| match op {
            Op::Attach(chip, _) => Some(chip),
            _ => None,
        })
        .collect()
}

#[test]
fn chips_sit_over_the_field_and_wrap_when_narrow() {
    for (w, h) in [(1280, 800), (390, 800)] {
        let mut scene = scene(w, h);
        let before = scene.geometry.viewport.height;
        let ids = drop_files(&mut scene, &["chart.png", "notes.txt", "clip.mp4"]);
        assert_eq!(ids.len(), 3);
        let strip = scene.chip_strip();
        let field = scene.geometry.field;
        // The transcript gives the strip its room.
        assert_eq!(before - scene.geometry.viewport.height, strip.height);
        assert_eq!((strip.chips.len(), strip.more), (3, 0));
        for placed in &strip.chips {
            assert!(placed.frame.x >= field.x);
            assert!(placed.frame.x + placed.frame.width as i32 <= field.x + field.width as i32);
            assert!(placed.frame.y + (placed.frame.height as i32) < field.y);
            assert!(
                placed
                    .frame
                    .contains(placed.remove.x + 1, placed.remove.y + 1)
            );
        }
        let rows: std::collections::BTreeSet<_> = strip.chips.iter().map(|p| p.frame.y).collect();
        if w >= 1280 {
            assert_eq!(rows.len(), 1, "three chips share a row at {w}");
        } else {
            assert!(rows.len() > 1, "chips wrap at {w}");
        }
        // Each chip's × is a control, before the field in the page.
        let controls = scene.controls();
        let remove = controls
            .iter()
            .position(|(c, _)| *c == Control::Chip(0, Part::Remove))
            .unwrap();
        let input = controls
            .iter()
            .position(|(c, _)| *c == Control::Input)
            .unwrap();
        assert!(remove < input);
        scene.draw(&mut Surface::new(w, h));
    }
}

#[test]
fn ten_files_all_show_and_a_low_window_counts_the_rest() {
    let names: Vec<_> = (0..MAX_ATTACHMENTS).map(|n| format!("{n}.png")).collect();
    let names: Vec<_> = names.iter().map(|n| n.as_str()).collect();
    for (w, h, all) in [(1280, 800, true), (390, 844, true), (390, 420, false)] {
        let mut scene = scene(w, h);
        drop_files(&mut scene, &names);
        let strip = scene.chip_strip();
        assert_eq!(strip.chips.len() + strip.more, names.len());
        assert_eq!(strip.more == 0, all, "{w}x{h}");
        // The room's head stays clear, and the transcript keeps a line.
        let top = strip.chips[0].frame.y;
        assert!(top >= scene.geometry.viewport.y + LEAST, "{w}x{h}: {top}");
        assert!(scene.geometry.viewport.height > 0);
        scene.draw(&mut Surface::new(w, h));
    }
}

#[test]
fn the_hand_over_a_chip_is_open_and_closes_as_it_carries() {
    let mut scene = scene(1280, 800);
    drop_files(&mut scene, &["a.png", "b.png"]);
    let strip = scene.chip_strip();
    let (tile, x) = (strip.chips[0].frame, strip.chips[0].remove);
    scene.event(Event::Move(x.x + 4, x.y + 4), 0);
    assert_eq!(scene.cursor(), Cursor::Pointer);
    scene.event(Event::Move(tile.x + 20, tile.y + 25), 0);
    assert_eq!(scene.cursor(), Cursor::Grab);
    scene.event(Event::Down, 0);
    scene.event(Event::Move(tile.x + 60, tile.y + 25), 0);
    assert_eq!(scene.cursor(), Cursor::Grabbing);
    scene.event(Event::Up, 0);
    assert_eq!(scene.cursor(), Cursor::Grab);
}

#[test]
fn a_chip_moves_where_it_is_dropped() {
    let mut chips = Chips::default();
    for name in ["a", "b", "c"] {
        chips.add(0, Source::Path(name.into()));
    }
    let names =
        |chips: &Chips| -> Vec<String> { chips.list(0).iter().map(|c| c.name.clone()).collect() };
    assert!(chips.reorder(0, 0, 2));
    assert_eq!(names(&chips), ["b", "c", "a"]);
    assert!(chips.reorder(0, 2, 0));
    assert_eq!(names(&chips), ["a", "b", "c"]);
    assert!(!chips.reorder(0, 1, 1) && !chips.reorder(0, 0, 3) && !chips.reorder(1, 0, 1));
}

#[test]
fn dragging_a_chip_puts_it_in_another_place_and_the_send_follows() {
    let mut scene = scene(1280, 800);
    let ids = drop_files(&mut scene, &["a.png", "b.png", "c.png"]);
    for (n, id) in ids.iter().enumerate() {
        scene.chat_result(0, uploaded(*id, &format!("f{n}")));
    }
    let names = |scene: &ChatScene| -> Vec<String> {
        scene.chips.list(0).iter().map(|c| c.name.clone()).collect()
    };
    // The tile, away from the chip's buttons.
    let grip = |scene: &ChatScene, n: usize| {
        let f = scene.chip_strip().chips[n].frame;
        (f.x + 20, f.y + f.height as i32 / 2)
    };
    // A click without a move leaves the order.
    let (x, y) = grip(&scene, 0);
    scene.event(Event::Move(x, y), 0);
    scene.event(Event::Down, 0);
    scene.event(Event::Up, 0);
    assert_eq!(names(&scene), ["a.png", "b.png", "c.png"]);
    // Escape puts a carried chip back.
    scene.event(Event::Down, 0);
    let (x, y) = grip(&scene, 2);
    scene.event(Event::Move(x, y), 0);
    scene.event(Event::Key(Key::Escape), 0);
    scene.event(Event::Up, 0);
    assert_eq!(names(&scene), ["a.png", "b.png", "c.png"]);
    // Carried over the last chip and let go, the first lands after it.
    let (x, y) = grip(&scene, 0);
    scene.event(Event::Move(x, y), 0);
    scene.event(Event::Down, 0);
    let (x, y) = grip(&scene, 2);
    scene.event(Event::Move(x - 3, y), 0);
    scene.event(Event::Move(x, y), 0);
    scene.draw(&mut Surface::new(1280, 800));
    scene.event(Event::Up, 0);
    assert_eq!(names(&scene), ["b.png", "c.png", "a.png"]);
    assert!(scene.take_action().is_none());
    scene.focus.focused = Some(Control::Input);
    scene.event(Event::Key(Key::Enter), 0);
    assert!(matches!(
        scene.take_action(),
        Some(Action::Files { files, .. }) if files == ["f1", "f2", "f0"]
    ));
}

#[test]
fn the_worker_moves_a_chip_from_progress_to_ready_or_failed() {
    let mut scene = scene(1280, 800);
    let ids = drop_files(&mut scene, &["a.png", "b.png"]);
    scene.chat_result(
        0,
        ResultView::ChipProgress {
            chip: ids[0],
            sent: 50,
            total: 100,
        },
    );
    assert_eq!(scene.chips.list(0)[0].progress(), Some(0.5));
    assert_eq!(
        scene.chip_words(0).unwrap(),
        format!("Załącznik 1: {} 50%", web!("attachment.uploading"))
    );
    scene.chat_result(
        0,
        ResultView::ChipFailed {
            chip: ids[0],
            refusal: Refusal::TooLarge,
        },
    );
    assert_eq!(scene.chips.list(0)[0].status(), web!("api.tooLarge"));
    // A failed chip offers to try again, before its ×.
    let order = crate::accessibility::reading_order(&scene);
    let pair = [Part::Retry, Part::Remove].map(|part| Control::Chip(0, part));
    assert!(order.windows(2).any(|w| w == pair));
    scene.activate(Control::Chip(0, Part::Retry));
    assert!(matches!(
        scene.take_uploads().as_slice(),
        [(0, Op::Attach(chip, Source::Path(_)))] if *chip == ids[0]
    ));
    // Bytes counted after the file is up change nothing.
    scene.chat_result(0, uploaded(ids[1], "f2"));
    scene.chat_result(
        0,
        ResultView::ChipProgress {
            chip: ids[1],
            sent: 1,
            total: 2,
        },
    );
    assert_eq!(scene.chips.list(0)[1].state, State::Ready("f2".into()));
    // An answer for a chip that is gone finds nothing.
    assert!(scene.chip_result(&uploaded(999, "f9")));
}

#[test]
fn removing_a_chip_stops_its_upload_and_keeps_the_keyboard_near() {
    let mut scene = scene(1280, 800);
    let ids = drop_files(&mut scene, &["a.png", "b.png"]);
    scene.chat_result(0, uploaded(ids[1], "f2"));
    scene.activate(Control::Chip(0, Part::Remove));
    assert!(matches!(
        scene.take_uploads().as_slice(),
        [(0, Op::Detach(chip))] if *chip == ids[0]
    ));
    assert_eq!(scene.focus.focused, Some(Control::Chip(0, Part::Remove)));
    // A file already up has nothing to stop.
    scene.activate(Control::Chip(0, Part::Remove));
    assert!(scene.take_uploads().is_empty());
    assert_eq!(scene.focus.focused, Some(Control::Input));
    assert!(!scene.chips.any(0) && !scene.has_drafts());
}

#[test]
fn send_waits_for_the_files_and_takes_only_its_own() {
    let mut scene = scene(1280, 800);
    let ids = drop_files(&mut scene, &["a.png"]);
    scene.event(Event::Text("hello".into()), 0);
    scene.event(Event::Key(Key::Enter), 0);
    assert!(scene.take_action().is_none());
    let tree = Snapshot::new(1., None, Some(&scene));
    let send = tree
        .items
        .iter()
        .find(|i| *i.target() == Target::Shell(Control::Send))
        .unwrap();
    assert_eq!(send.node.label(), Some(web!("composer.waitForAttachments")));
    let remove = tree
        .items
        .iter()
        .find(|i| *i.target() == Target::Shell(Control::Chip(0, Part::Remove)))
        .unwrap();
    assert_eq!(remove.node.label(), Some("Usuń załącznik 1"));
    scene.chat_result(0, uploaded(ids[0], "f1"));
    scene.event(Event::Key(Key::Enter), 0);
    assert_eq!(
        scene.take_action(),
        Some(Action::Files {
            room: 0,
            reply: None,
            content: "hello".into(),
            files: vec!["f1".into()],
        })
    );
    // While the server thinks, more words and another file arrive.
    scene.event(Event::Text(" again".into()), 0);
    scene.event(Event::Blur, 0);
    assert!(scene.drop_hover(true));
    let later = drop_files(&mut scene, &["film.MOV"]);
    assert_eq!(later.len(), 1);
    assert!(!scene.chips.hover);
    scene.finish_send(0, None);
    assert_eq!(scene.room().draft.body, "again");
    let left: Vec<_> = scene.chips.list(0).iter().map(|c| c.id).collect();
    assert_eq!(left, later);
}

#[test]
fn a_refused_send_keeps_the_words_and_the_files() {
    let mut scene = scene(1280, 800);
    let ids = drop_files(&mut scene, &["a.png"]);
    scene.chat_result(0, uploaded(ids[0], "f1"));
    // Files alone are a message, as on the web, with no empty code block
    // even in code mode.
    // Code mode sends with the submit chord; Enter breaks the line there.
    scene.rooms[0].draft.code.on = true;
    scene.event(Event::Key(Key::Submit), 0);
    assert!(matches!(
        scene.take_action(),
        Some(Action::Files { content, files, .. }) if content.is_empty() && files == ["f1"]
    ));
    scene.finish_send(0, Some("Błąd"));
    assert!(scene.chips.any(0));
    scene.event(Event::Key(Key::Submit), 0);
    assert!(matches!(scene.take_action(), Some(Action::Files { .. })));
    scene.finish_send(0, None);
    assert!(!scene.chips.any(0));
}

#[test]
fn a_paste_takes_files_only_in_a_field_with_the_keyboard() {
    let mut scene = scene(1280, 800);
    scene.focus.focused = Some(Control::Input);
    assert!(scene.pastes_files());
    // The app hands pasted files in as dropped ones.
    drop_files(&mut scene, &["image.png"]);
    assert_eq!(scene.chips.list(0)[0].name, "image.png");
    assert_eq!(scene.chips.list(0)[0].badge(), "PNG");
    // Text that names a file is only text.
    scene.event(Event::Text("notes.txt".into()), 0);
    assert_eq!(scene.room().draft.body, "notes.txt");
    assert_eq!(scene.chips.list(0).len(), 1);
    // A picture comes in by its pixels, named as a browser names it, and
    // says it is being prepared until its PNG starts to go.
    assert!(scene.paste_picture(1, 1, vec![1, 2, 3, 4]));
    let ops = scene.take_uploads();
    let [
        (
            0,
            Op::Attach(
                chip,
                Source::Picture {
                    width: 1,
                    height: 1,
                    rgba,
                },
            ),
        ),
    ] = ops.as_slice()
    else {
        panic!("{ops:?}")
    };
    assert_eq!(rgba.len(), 4);
    let picture = &scene.chips.list(0)[1];
    assert_eq!(picture.name, "image.png");
    assert_eq!(picture.status(), web!("attachment.uploading"));
    scene.chat_result(
        0,
        ResultView::ChipProgress {
            chip: *chip,
            sent: 10,
            total: 70,
        },
    );
    assert_eq!(
        scene.chips.list(0)[1].status(),
        web!("attachment.uploading")
    );
    // On the server its name stands alone; the server's size is kept.
    scene.chat_result(
        0,
        ResultView::ChipReady {
            chip: *chip,
            file: Box::new(stellarr_client::chat_ops::Attachment {
                id: "f9".into(),
                size: 70,
                ..Default::default()
            }),
        },
    );
    assert_eq!(scene.chips.list(0)[1].size, 70);
    assert!(scene.chip_strip().chips[1].status.is_empty());
    scene.focus.focused = Some(Control::Channel(1));
    assert!(!scene.pastes_files() && !scene.paste_picture(1, 1, vec![0; 4]));
    scene.open_social();
    assert!(!scene.pastes_files());
}

#[test]
fn kept_files_wait_for_a_press_before_those_added_since() {
    use crate::accessibility::{Snapshot, Target};
    use crate::drafts::Spot;
    use stellarr_client::{chat_ops::uploads::Waiting, drafts::Draft};
    crate::language::sign_in(crate::language::Locale::Pl);
    let mut scene = scene(1280, 800);
    let ids = drop_files(&mut scene, &["nowy.png"]);
    scene.chat_result(0, uploaded(ids[0], "f0"));
    let kept: Vec<Waiting> = ["a.png", "b.txt"]
        .map(|name| Source::Path(name.into()).into())
        .into();
    let draft = Draft {
        files: kept.clone(),
        ..Draft::default()
    };
    scene.put_draft(Spot::Room(0), &draft);
    // The same draft again brings nothing twice.
    scene.put_draft(Spot::Room(0), &draft);
    let names: Vec<_> = scene.chips.list(0).iter().map(|c| &*c.name).collect();
    assert_eq!(names, ["a.png", "b.txt", "nowy.png"]);
    // Nothing goes up by itself, and the message waits for both.
    assert!(scene.take_uploads().is_empty() && scene.chips.blocked(0));
    let strip = scene.chip_strip();
    assert!(strip.chips[0].status.is_empty() && strip.chips[0].retry.is_some());
    assert!(strip.chips[2].retry.is_none());
    let tree = Snapshot::new(1., None, Some(&scene));
    let at = |target| tree.items.iter().find(|i| *i.target() == target).unwrap();
    let button = at(Target::Shell(Control::Chip(1, Part::Retry)));
    assert_eq!(
        button.node.label(),
        Some("Przygotuj załącznik 2 do wysłania")
    );
    scene.draw(&mut Surface::new(1280, 800));
    for (n, file) in kept.iter().enumerate() {
        scene.press_chip(n, Part::Retry);
        let sent = scene.take_uploads();
        let [(0, Op::Attach(chip, source))] = sent.as_slice() else {
            panic!("{sent:?}")
        };
        assert_eq!(*source, file.source);
        scene.chat_result(0, uploaded(*chip, &format!("k{n}")));
    }
    assert!(!scene.chips.blocked(0));
    // The files are held under the ids they were kept by, in their order.
    scene.held_drafts(|spot, held| {
        assert!(spot == Spot::Room(0) && held.text.is_empty());
        assert_eq!(held.files[..2], [&kept[0], &kept[1]]);
        assert_eq!(held.files.len(), 3);
    });
}

#[test]
fn a_scene_rebuilt_on_the_same_server_takes_the_chips_over() {
    let mut old = scene(1280, 800);
    let ids = drop_files(&mut old, &["a.png", "b.png"]);
    old.chat_result(0, uploaded(ids[0], "f0"));
    let rooms = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
    let mut new = scene(1280, 800);
    new.restore_drafts(old, &rooms(&["x", "y"]), &rooms(&["y", "x"]));
    // The first is on the server already; the other's upload was cut off.
    let list = new.chips.list(1);
    assert!(matches!(&list[0].state, State::Ready(id) if id == "f0"));
    assert_eq!(list[1].state, State::Restored);
    assert!(new.chips.list(0).is_empty() && new.take_uploads().is_empty());
}

#[test]
fn a_channel_that_leaves_the_list_keeps_its_chips_for_its_return() {
    let mut scene = scene(1280, 800);
    scene.chips.add(1, Source::Path("a.png".into()));
    scene.shell.order = vec![0];
    scene.retain_threads();
    assert!(scene.has_drafts());
    assert_eq!(scene.chips.list(1).len(), 1);
}

#[test]
fn the_drop_overlay_shows_while_files_are_held() {
    let mut scene = scene(1280, 800);
    assert!(scene.drop_hover(true));
    assert!(!scene.drop_hover(true));
    let mut s = Surface::new(1280, 800);
    scene.draw(&mut s);
    drop_files(&mut scene, &["a.png"]);
    assert!(!scene.chips.hover);
    assert!(scene.drop_hover(true) && scene.drop_hover(false));
    // Nothing to drop on while the conversations are open.
    scene.open_social();
    assert!(!scene.drop_hover(true));
}

#[test]
fn an_edit_leaves_the_chips_waiting() {
    let mut scene = scene(1280, 800);
    let mut mine = stellarr_client::Message {
        id: "m".into(),
        channel_id: "c".into(),
        content: "Hej".into(),
        created_at: "2026-12-19T17:40:00Z".into(),
        ..Default::default()
    };
    mine.author.id = "me".into();
    mine.author.display_name = "Me".into();
    let mine = std::sync::Arc::new(mine);
    let row = crate::Message {
        raw: Some(&mine),
        id: &mine.id,
        name: &mine.author.display_name,
        author_id: &mine.author.id,
        created_at: &mine.created_at,
        own: true,
        edited: false,
        likes: 0,
        liked: false,
        reply: None,
        content: &mine.content,
    };
    scene.snapshot(0, [row], false);
    drop_files(&mut scene, &["a.png"]);
    assert!(scene.chips_go());
    // The message is edited where it is and goes without the files, which
    // wait for the next post.
    scene.activate(Control::Edit(0));
    scene.event(Event::Text("!".into()), 0);
    scene.event(Event::Key(Key::Enter), 0);
    assert_eq!(
        scene.take_action(),
        Some(Action::Edit(0, "m".into(), "Hej!".into()))
    );
    assert!(scene.chips_go());
}

#[test]
#[ignore = "writes composer chip previews to STELLARR_PREVIEW_DIR"]
fn preview_chips() {
    for (w, h) in [(1280, 800), (390, 760)] {
        let mut scene = scene(w, h);
        let ids = drop_files(
            &mut scene,
            &[
                "quarterly-report-final-version.pdf",
                "chart.png",
                "voice-note.ogg",
                "archive.tar.gz",
            ],
        );
        scene.chat_result(
            0,
            ResultView::ChipProgress {
                chip: ids[0],
                sent: 3 << 20,
                total: 8 << 20,
            },
        );
        scene.chat_result(0, uploaded(ids[1], "f2"));
        scene.chat_result(
            0,
            ResultView::ChipFailed {
                chip: ids[3],
                refusal: Refusal::TooLarge,
            },
        );
        scene.event(Event::Text("Raport i wykres".into()), 0);
        let mut s = Surface::new(w, h);
        scene.draw(&mut s);
        crate::room_header::preview(&s, &format!("chips-{w}"));
        // The chart carried over the voice note.
        let strip = scene.chip_strip();
        let at = |n: usize| {
            let f = strip.chips.iter().find(|p| p.n == n).unwrap().frame;
            (f.x + 20, f.y + f.height as i32 / 2)
        };
        let ((x, y), (to_x, to_y)) = (at(1), at(2));
        scene.event(Event::Move(x, y), 0);
        scene.event(Event::Down, 0);
        scene.event(Event::Move(to_x + 30, to_y + 6), 0);
        let mut s = Surface::new(w, h);
        scene.draw(&mut s);
        crate::room_header::preview(&s, &format!("carry-{w}"));
        scene.event(Event::Key(Key::Escape), 0);
        scene.event(Event::Up, 0);
        scene.drop_hover(true);
        let mut s = Surface::new(w, h);
        scene.draw(&mut s);
        crate::room_header::preview(&s, &format!("drop-{w}"));
    }
}
