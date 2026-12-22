use super::super::sorting::Sort;
use super::super::tests::{ADMIN, act, answer, asked, click, full, next, opened, shown, typed};
use super::*;
use stellarr_client::from_json;
use stellarr_client::voice::board::{
    Edit as SoundEdit, Pcm, Request as BoardOp, Source as Recording, View as BoardView, Waveform,
};
fn wave(seconds: f64) -> ResultView {
    ResultView::Waveform(Box::new(Waveform {
        duration: seconds,
        peaks: vec![0.5; 96],
        pcm: Pcm::from_samples(vec![0.; (seconds * 48_000.) as usize]),
    }))
}
fn board_sent(s: &mut ChatScene) -> Option<BoardOp> {
    match next(s) {
        Some(Op::Board(r)) => Some(*r),
        _ => None,
    }
}
fn board_of(ids: &[&str], manage: bool) -> stellarr_client::voice::board::Board {
    let sounds: Vec<String> = ids
        .iter()
        .map(|id| {
            format!(
                r#"{{"id":"{id}","name":"Dźwięk {id}","glyph":"👏","url":"/assets/a","durationSeconds":2.0,"trimStartSeconds":0.0,"trimEndSeconds":1.5}}"#
            )
        })
        .collect();
    from_json(&format!(
        r#"{{"sounds":[{}],"settings":{{"everyoneCanPlay":true,"rateLimited":false}},"canManage":{manage},"canPlay":true}}"#,
        sounds.join(",")
    ))
}
/// Answers a board write with the board the server holds now.
fn sounds_answer(s: &mut ChatScene, ids: &[&str], manage: bool) {
    let board = board_of(ids, manage);
    s.chat_result(0, ResultView::Board(Box::new(BoardView::Board(board))));
}
/// Reads the sheet again, its board holding these sounds.
fn reread_sounds(s: &mut ChatScene, ids: &[&str], manage: bool) {
    s.reload_sheet();
    assert!(matches!(next(s), Some(Op::Admin(Request::Sheet))));
    answer_sheet(s, ids, manage);
}
fn answer_sheet(s: &mut ChatScene, ids: &[&str], manage: bool) {
    let mut c = full(ADMIN);
    c.board = Some(board_of(ids, manage));
    s.chat_result(0, ResultView::Admin(Panel::Sheet(c)));
}
fn page_open(s: &ChatScene) -> bool {
    s.sheet_frame().wave.is_some()
}

#[test]
fn soundboard_rows_follow_management() {
    let mut s = opened(1280, 800, ADMIN, "owner", Pane::Sounds);
    let text = shown(&s);
    assert!(text.contains("Brawa") && text.contains("1,5 s"), "{text}");
    for wanted in [
        Act::PlaySound("b1".into()),
        Act::EditSound("b1".into()),
        Act::RemoveSound("b1".into(), "Brawa".into()),
        Act::AddSound,
        Act::Rules(false, false),
    ] {
        act(&s, |a| *a == wanted);
    }
    assert!(
        s.sheet_frame()
            .rect(&Hit::Grip(Sort::Sound("b1".into())))
            .is_some()
    );
    // Without management the list is read only, as on the web.
    reread_sounds(&mut s, &["b1"], false);
    s.sheet_act(Act::AddSound);
    assert!(s.take_action().is_none());
    let f = s.sheet_frame();
    assert!(f.rect(&Hit::Grip(Sort::Sound("b1".into()))).is_none());
    let acts: Vec<_> = f
        .targets
        .iter()
        .filter_map(|(_, h, _)| match h {
            Hit::Act(a) => Some(a.clone()),
            _ => None,
        })
        .collect();
    assert!(acts.contains(&Act::PlaySound("b1".into())));
    assert!(
        !acts
            .iter()
            .any(|a| matches!(a, Act::EditSound(_) | Act::RemoveSound(..) | Act::Rules(..)))
    );
    assert!(shown(&s).contains(web!("settings.soundboardUnsupported")));
    // Removing asks first, with the web's copy.
    reread_sounds(&mut s, &["b1"], true);
    click(
        &mut s,
        Hit::Act(Act::RemoveSound("b1".into(), "Dźwięk b1".into())),
    );
    let asked = asked(&s);
    assert!(asked.contains(web!("settings.deleteSoundTitle")));
    assert!(asked.contains("Dźwięk b1") && asked.contains("1,5 s"));
    answer(&mut s, true);
    assert!(matches!(board_sent(&mut s), Some(BoardOp::Remove(id)) if id == "b1"));
    s.chat_result(0, ResultView::Error("Brak dostępu."));
    assert_eq!(s.sheet.error, web!("settings.soundDeleteFailed"));
}

#[test]
fn a_new_sound_is_read_trimmed_and_created() {
    let mut s = opened(1280, 800, ADMIN, "owner", Pane::Sounds);
    click(&mut s, Hit::Act(Act::AddSound));
    assert_eq!(s.take_action(), Some(Action::BrowseSound));
    let path = PathBuf::from("/tmp/Długi klakson.wav");
    s.sound_selected(path.clone());
    assert!(matches!(
        next(&mut s),
        Some(Op::Waveform(Recording::File(p))) if p == path
    ));
    assert!(!page_open(&s), "the page waits for the recording");
    s.chat_result(0, wave(20.));
    assert!(page_open(&s));
    let d = s.sheet.sound.as_ref().unwrap();
    assert_eq!((d.start, d.end, d.glyph.as_str()), (0., 15., "🔊"));
    assert_eq!(s.sheet.loose[0].body, "Długi klakson");
    // The end cannot pass fifteen seconds after the start.
    click(&mut s, Hit::Trim(Edge::End));
    for _ in 0..3 {
        s.event(Event::Key(Key::Right), 0);
    }
    assert_eq!(s.sheet.sound.as_ref().unwrap().end, 15.);
    click(&mut s, Hit::Trim(Edge::Start));
    for _ in 0..4 {
        s.event(Event::Key(Key::Right), 0);
    }
    let d = s.sheet.sound.as_ref().unwrap();
    assert!((d.start - 0.2).abs() < 1e-9 && d.end == 15.);
    typed(&mut s, Hit::Field(LOOSE), "Klakson");
    click(&mut s, Hit::Act(Act::SaveSound));
    match board_sent(&mut s) {
        Some(BoardOp::Create(p, edit)) => {
            assert_eq!(p, path);
            assert_eq!(
                edit,
                SoundEdit {
                    name: "Klakson".into(),
                    glyph: "🔊".into(),
                    start_ms: 200,
                    end_ms: 15_000
                }
            );
        }
        other => panic!("unexpected {other:?}"),
    }
    // A refusal keeps the page with the web's message.
    s.chat_result(0, ResultView::Error("Koniec wykracza poza czas nagrania."));
    assert!(page_open(&s));
    assert_eq!(s.sheet.error, web!("settings.soundSaveFailed"));
    assert!(matches!(next(&mut s), Some(Op::Admin(Request::Sheet))));
    s.chat_result(0, ResultView::Admin(Panel::Sheet(full(ADMIN))));
    assert!(page_open(&s), "a new sound has nothing to lose");
    click(&mut s, Hit::Act(Act::SaveSound));
    assert!(board_sent(&mut s).is_some());
    sounds_answer(&mut s, &["b1", "b2"], true);
    assert!(s.sheet.sound.is_none() && !page_open(&s));
    assert!(shown(&s).contains("Dźwięk b2"));
}

#[test]
fn a_sound_that_cannot_be_read_leaves_the_list_with_why() {
    let mut s = opened(1280, 800, ADMIN, "owner", Pane::Sounds);
    s.sound_selected(PathBuf::from("/tmp/zepsuty.mp3"));
    assert!(next(&mut s).is_some());
    s.chat_result(
        0,
        ResultView::Error("Nieobsługiwany lub uszkodzony dźwięk."),
    );
    assert!(s.sheet.sound.is_none());
    assert_eq!(s.sheet.error, web!("settings.soundReadFailed"));
    click(&mut s, Hit::Act(Act::EditSound("b1".into())));
    assert!(matches!(
        next(&mut s),
        Some(Op::Waveform(Recording::Sound(id))) if id == "b1"
    ));
    s.chat_result(0, ResultView::Error("Brak dostępu."));
    assert_eq!(s.sheet.error, web!("settings.soundWaveformFailed"));
    // A file chosen without management is ignored.
    reread_sounds(&mut s, &["b1"], false);
    s.sound_selected(PathBuf::from("/tmp/a.wav"));
    assert!(s.sheet.sound.is_none() && next(&mut s).is_none());
}

#[test]
fn editing_trims_a_saved_sound_and_closes_when_it_goes() {
    let mut s = opened(1280, 800, ADMIN, "owner", Pane::Sounds);
    click(&mut s, Hit::Act(Act::EditSound("b1".into())));
    assert!(next(&mut s).is_some());
    s.chat_result(0, wave(2.));
    let d = s.sheet.sound.as_ref().unwrap();
    assert_eq!((d.start, d.end, d.glyph.as_str()), (0., 1.5, "👏"));
    assert_eq!(s.sheet.loose[0].body, "Brawa");
    // The kept stretch moves whole and stays inside the recording.
    let plot = s.sheet_frame().wave.unwrap();
    let (r, _) = s.sheet_frame().rect(&Hit::Trim(Edge::Selection)).unwrap();
    let y = r.y + r.height as i32 / 2;
    s.event(Event::Move(r.x + 10, y), 0);
    s.event(Event::Down, 0);
    assert!(s.grip_under(r.x + 10, y) && s.holds_pointer());
    s.event(Event::Move(plot.x + plot.width as i32 + 40, y), 0);
    s.event(Event::Up, 0);
    let d = s.sheet.sound.as_ref().unwrap();
    assert!((d.start - 0.5).abs() < 1e-9 && (d.end - 2.).abs() < 1e-9);
    // Dragging the start past the end keeps the shortest clip.
    let (r, _) = s.sheet_frame().rect(&Hit::Trim(Edge::Start)).unwrap();
    s.event(Event::Move(r.x + 9, y), 0);
    s.event(Event::Down, 0);
    s.event(Event::Move(plot.x + plot.width as i32, y), 0);
    s.event(Event::Up, 0);
    let d = s.sheet.sound.as_ref().unwrap();
    assert!((d.end - d.start - 0.15).abs() < 1e-9);
    click(&mut s, Hit::Act(Act::SaveSound));
    assert!(matches!(
        board_sent(&mut s),
        Some(BoardOp::Change(id, e)) if id == "b1" && e.start_ms == 1850 && e.end_ms == 2000
    ));
    s.chat_result(0, ResultView::Error("Nie znaleziono."));
    assert_eq!(s.sheet.error, web!("settings.soundSaveFailed"));
    // Deleted elsewhere: the read after the refusal closes the page and
    // says why.
    assert!(matches!(next(&mut s), Some(Op::Admin(Request::Sheet))));
    let mut gone = full(ADMIN);
    gone.board.as_mut().unwrap().sounds.clear();
    s.chat_result(0, ResultView::Admin(Panel::Sheet(gone)));
    assert!(s.sheet.sound.is_none());
    assert!(
        s.sheet
            .error
            .contains(tr!("usunięto", "deleted", "gelöscht"))
    );
}

#[test]
fn losing_management_or_leaving_closes_the_sound_page() {
    let mut s = opened(1280, 800, ADMIN, "owner", Pane::Sounds);
    click(&mut s, Hit::Act(Act::EditSound("b1".into())));
    assert!(next(&mut s).is_some());
    s.chat_result(0, wave(2.));
    reread_sounds(&mut s, &["b1"], false);
    assert!(s.sheet.sound.is_none() && s.sheet.loose.is_empty());
    reread_sounds(&mut s, &["b1"], true);
    click(&mut s, Hit::Act(Act::EditSound("b1".into())));
    assert!(next(&mut s).is_some());
    s.chat_result(0, wave(2.));
    // The page reads from its title: the symbol is the next stop. The back
    // button returns to the list, and so does another pane.
    s.event(Event::Tab { reverse: false }, 0);
    assert_eq!(s.sheet.focus, Some(Hit::Act(Act::SoundGlyph)));
    click(&mut s, Hit::Back);
    assert!(s.sheet.sound.is_none());
    click(&mut s, Hit::Act(Act::EditSound("b1".into())));
    assert!(next(&mut s).is_some());
    s.chat_result(0, wave(2.));
    click(&mut s, Hit::Nav(Pane::Emoji));
    assert!(s.sheet.sound.is_none() && s.sheet.pane == Pane::Emoji);
}

#[test]
fn a_late_recording_never_lands_on_another_sound() {
    let mut s = opened(1280, 800, ADMIN, "owner", Pane::Sounds);
    reread_sounds(&mut s, &["b1", "b2"], true);
    s.sheet_act(Act::EditSound("b1".into()));
    assert!(next(&mut s).is_some());
    s.sheet_act(Act::CloseSound);
    assert!(s.sheet.sound.is_none());
    // The next sound waits for the first read to finish.
    s.sheet_act(Act::EditSound("b2".into()));
    s.sound_selected(PathBuf::from("/tmp/a.wav"));
    assert!(s.sheet.sound.is_none() && next(&mut s).is_none());
    s.chat_result(0, wave(2.));
    assert!(s.sheet.sound.is_none() && s.sheet.queue.is_empty());
    s.sheet_act(Act::EditSound("b2".into()));
    assert!(matches!(
        next(&mut s),
        Some(Op::Waveform(Recording::Sound(id))) if id == "b2"
    ));
}

#[test]
fn closing_the_sheet_closes_the_symbol_grid() {
    let mut s = opened(1280, 800, ADMIN, "owner", Pane::Sounds);
    s.sheet_act(Act::EditSound("b1".into()));
    assert!(next(&mut s).is_some());
    s.chat_result(0, wave(2.));
    s.sheet_act(Act::SoundGlyph);
    assert!(s.emoji.is_open());
    s.close_server_settings();
    assert!(!s.sheet.open && !s.emoji.is_open());
}

#[test]
fn the_symbol_comes_from_the_emoji_grid() {
    let mut s = opened(1280, 800, ADMIN, "owner", Pane::Sounds);
    click(&mut s, Hit::Act(Act::EditSound("b1".into())));
    assert!(next(&mut s).is_some());
    s.chat_result(0, wave(2.));
    click(&mut s, Hit::Act(Act::SoundGlyph));
    assert!(s.sheet.sound.as_ref().unwrap().picking && s.emoji.is_open());
    s.event(Event::Text("uśmiech".into()), 0);
    s.event(Event::Key(Key::Enter), 0);
    assert_eq!(s.sheet.sound.as_ref().unwrap().glyph, "😀");
    assert!(!s.sheet.sound.as_ref().unwrap().picking);
    // Escape closes only the grid.
    click(&mut s, Hit::Act(Act::SoundGlyph));
    s.event(Event::Key(Key::Escape), 0);
    assert!(s.sheet.sound.is_some());
}

#[test]
fn sounds_move_by_their_handles_and_a_refusal_reads_again() {
    let mut s = opened(1280, 800, ADMIN, "owner", Pane::Sounds);
    reread_sounds(&mut s, &["b1", "b2", "b3"], true);
    hold(&mut s, "b3", -96);
    s.event(Event::Up, 0);
    assert!(matches!(
        board_sent(&mut s),
        Some(BoardOp::Order(ids)) if ids == ["b3", "b1", "b2"]
    ));
    let order: Vec<_> = s
        .sheet
        .board
        .as_ref()
        .unwrap()
        .sounds
        .iter()
        .map(|x| x.id.clone())
        .collect();
    assert_eq!(order, ["b3", "b1", "b2"], "shown at once");
    s.chat_result(0, ResultView::Error("Konflikt."));
    assert_eq!(s.sheet.error, web!("settings.soundOrderFailed"));
    assert!(matches!(next(&mut s), Some(Op::Admin(Request::Sheet))));
}

/// Takes the handle of `id` and holds its row `by` under its own place.
fn hold(s: &mut ChatScene, id: &str, by: i32) {
    let (r, _) = s
        .sheet_frame()
        .rect(&Hit::Grip(Sort::Sound(id.into())))
        .unwrap();
    s.event(Event::Move(r.x + 6, r.y + 6), 0);
    s.event(Event::Down, 0);
    s.event(Event::Move(r.x + 6, r.y + 6 + by), 0);
}

#[test]
fn a_carried_sound_takes_the_place_it_half_covers() {
    let mut s = opened(1280, 800, ADMIN, "owner", Pane::Sounds);
    reread_sounds(&mut s, &["b1", "b2", "b3"], true);
    // Rows are 48 px high; the first and the last place can be reached, and
    // the row stops there however far the pointer goes.
    for (id, by, wanted) in [
        ("b2", 20, None),
        ("b2", 30, Some(["b1", "b3", "b2"])),
        ("b2", -30, Some(["b2", "b1", "b3"])),
        ("b1", 300, Some(["b2", "b3", "b1"])),
    ] {
        hold(&mut s, id, by);
        s.event(Event::Up, 0);
        let sent = match board_sent(&mut s) {
            Some(BoardOp::Order(ids)) => Some(ids),
            _ => None,
        };
        let wanted = wanted.map(|ids| ids.map(String::from).to_vec());
        assert_eq!(sent, wanted, "{id} by {by}");
        if sent.is_some() {
            sounds_answer(&mut s, &["b1", "b2", "b3"], true);
        }
    }
    // Someone else changes the list under it: it lets go.
    hold(&mut s, "b1", 60);
    s.sheet_act(Act::Rules(false, false));
    assert!(board_sent(&mut s).is_some() && s.sheet.drag.is_some());
    sounds_answer(&mut s, &["b1", "b3"], true);
    assert!(s.sheet.drag.is_none());
}

#[test]
fn a_finger_gets_larger_targets_at_any_width() {
    for (w, finger, wanted) in [
        (360, false, (16, 32)),
        (360, true, (32, 44)),
        (1280, true, (32, 44)),
    ] {
        let mut s = opened(w, 800, ADMIN, "owner", Pane::Sounds);
        s.pointer_coarse(finger);
        let grip = Hit::Grip(Sort::Sound("b1".into()));
        let (r, _) = s.sheet_frame().rect(&grip).unwrap();
        assert_eq!((r.width, r.height), wanted, "{w} {finger}");
    }
}

#[test]
fn the_arrows_move_a_sound_without_waiting_for_the_server() {
    let mut s = opened(1280, 800, ADMIN, "owner", Pane::Sounds);
    reread_sounds(&mut s, &["b1", "b2", "b3"], true);
    s.sheet.focus = Some(Hit::Grip(Sort::Sound("b1".into())));
    // It is first already.
    s.event(Event::Key(Key::Up), 0);
    assert!(board_sent(&mut s).is_none());
    for wanted in [["b2", "b1", "b3"], ["b2", "b3", "b1"]] {
        s.event(Event::Key(Key::Down), 0);
        assert!(matches!(
            board_sent(&mut s),
            Some(BoardOp::Order(ids)) if ids == wanted
        ));
    }
    assert!(s.sheet.told.contains("Dźwięk b1") && s.sheet.told.contains('3'));
    // The answer to the first move does not take the second one back.
    sounds_answer(&mut s, &["b2", "b1", "b3"], true);
    assert_eq!(s.sound_ids(), ["b2", "b3", "b1"]);
    sounds_answer(&mut s, &["b2", "b3", "b1"], true);
    assert_eq!(s.sound_ids(), ["b2", "b3", "b1"]);
}

#[test]
fn leaving_the_page_returns_to_where_it_was_opened() {
    let mut s = opened(1280, 800, ADMIN, "owner", Pane::Sounds);
    let edit = Hit::Act(Act::EditSound("b1".into()));
    click(&mut s, edit.clone());
    assert!(next(&mut s).is_some());
    s.chat_result(0, wave(2.));
    // Without a name there is nothing to save.
    typed(&mut s, Hit::Field(LOOSE), " ");
    click(&mut s, Hit::Act(Act::SaveSound));
    assert!(board_sent(&mut s).is_none() && page_open(&s));
    click(&mut s, Hit::Act(Act::CloseSound));
    assert_eq!(s.sheet.focus, Some(edit));
}

#[test]
fn only_the_sound_asked_for_last_is_heard() {
    let mut s = opened(1280, 800, ADMIN, "owner", Pane::Sounds);
    reread_sounds(&mut s, &["b1", "b2"], true);
    let mut voice = stellarr_client::voice::fixture();
    voice.select(Some(0));
    s.voice = Some(voice);
    s.voice_update(stellarr_client::voice::Update::Connected(1));
    let clip = || {
        ResultView::Board(Box::new(BoardView::Preview(Pcm::from_samples(vec![
            0.;
            480
        ]))))
    };
    let playing = |s: &ChatScene| s.sheet.playing.as_ref().and_then(|p| p.id.clone());
    s.sheet_act(Act::PlaySound("b1".into()));
    assert!(
        shown(&s).contains("(gra)"),
        "shown as soon as it is pressed"
    );
    s.sheet_act(Act::PlaySound("b2".into()));
    assert!(next(&mut s).is_some());
    assert!(next(&mut s).is_some());
    s.chat_result(0, clip());
    assert_eq!(playing(&s), None);
    s.chat_result(0, clip());
    assert_eq!(playing(&s).as_deref(), Some("b2"));
    // Stopped before it came, it is not heard at all.
    s.sheet_act(Act::PlaySound("b1".into()));
    s.sheet_act(Act::PlaySound("b1".into()));
    assert!(next(&mut s).is_some());
    s.chat_result(0, clip());
    assert_eq!(playing(&s), None);
}

#[test]
fn a_saved_sound_is_heard_from_its_row() {
    let mut s = opened(1280, 800, ADMIN, "owner", Pane::Sounds);
    click(&mut s, Hit::Act(Act::PlaySound("b1".into())));
    assert!(matches!(
        board_sent(&mut s),
        Some(BoardOp::Preview(id, false)) if id == "b1"
    ));
    s.chat_result(
        0,
        ResultView::Board(Box::new(BoardView::Preview(Pcm::from_samples(vec![
            0.;
            480
        ])))),
    );
    // Without the voice engine the clip cannot play.
    assert_eq!(s.sheet.error, web!("soundboard.playFailed"));
    assert!(s.sheet.queue.is_empty());
}

#[test]
fn a_clip_heard_in_a_call_stops_from_its_row_and_ends_on_time() {
    let mut s = opened(1280, 800, ADMIN, "owner", Pane::Sounds);
    let mut voice = stellarr_client::voice::fixture();
    voice.select(Some(0));
    s.voice = Some(voice);
    s.voice_update(stellarr_client::voice::Update::Connected(1));
    let hear = |s: &mut ChatScene| {
        click(s, Hit::Act(Act::PlaySound("b1".into())));
        assert!(matches!(
            board_sent(s),
            Some(BoardOp::Preview(id, false)) if id == "b1"
        ));
        s.chat_result(
            0,
            ResultView::Board(Box::new(BoardView::Preview(Pcm::from_samples(vec![
                0.;
                48_000
            ])))),
        );
    };
    hear(&mut s);
    // The call's output plays it, and its row can stop it, as on the web.
    assert!(s.sheet.error.is_empty(), "{}", s.sheet.error);
    let row = |s: &ChatScene| s.sheet.playing.as_ref().and_then(|p| p.id.clone());
    assert_eq!(row(&s).as_deref(), Some("b1"));
    assert!(shown(&s).contains("(gra)"));
    // The window sleeps until the clip's second is over.
    assert_eq!(s.sound_deadline(), Some(0));
    s.sound_tick(5_000);
    let due = s.sound_deadline().unwrap();
    assert!((5_900..=6_001).contains(&due), "{due}");
    assert!(s.next_frame().is_some_and(|t| t <= due));
    click(&mut s, Hit::Act(Act::PlaySound("b1".into())));
    assert_eq!(row(&s), None);
    assert!(
        board_sent(&mut s).is_none(),
        "stopping asks the server nothing"
    );
    // Heard again, it ends by itself once its second is over.
    hear(&mut s);
    s.sheet.playing.as_mut().unwrap().ends = std::time::Instant::now();
    s.sound_tick(9_000);
    assert_eq!(row(&s), None);
    assert_eq!(s.sound_deadline(), None);
}

#[test]
#[ignore = "writes soundboard previews to STELLARR_PREVIEW_DIR"]
fn preview_sound_page() {
    use std::io::Write;
    let dir = std::path::PathBuf::from(std::env::var_os("STELLARR_PREVIEW_DIR").unwrap());
    for (w, h) in [(320, 680), (680, 760), (1280, 800)] {
        for (name, picking) in [("list", false), ("page", false), ("symbol", true)] {
            let mut s = opened(w, h, ADMIN, "owner", Pane::Sounds);
            reread_sounds(&mut s, &["b1", "b2", "b3"], true);
            if name != "list" {
                s.sound_selected(PathBuf::from("/tmp/Długi klakson.wav"));
                assert!(next(&mut s).is_some());
                let peaks = (0..96)
                    .map(|i| 0.1 + ((i * 37) % 90) as f32 / 100.)
                    .collect();
                s.chat_result(
                    0,
                    ResultView::Waveform(Box::new(Waveform {
                        duration: 20.,
                        peaks,
                        pcm: Pcm::from_samples(vec![]),
                    })),
                );
                s.sheet.sound.as_mut().unwrap().start = 2.5;
                s.sheet.sound.as_mut().unwrap().end = 9.;
            }
            if picking {
                s.sheet_act(Act::SoundGlyph);
            }
            let mut surface = Surface::new(w, h);
            s.draw(&mut surface);
            let path = dir.join(format!("sounds-{w}-{name}.ppm"));
            let mut out = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
            write!(out, "P6\n{w} {h}\n255\n").unwrap();
            for p in surface.pixels().as_chunks::<4>().0 {
                out.write_all(&p[..3]).unwrap()
            }
            out.flush().unwrap()
        }
    }
}

/// Every row but the first has a line over it that pushes what is in it half a
/// pixel down. On a phone, whose list begins 0.39 px under a whole one, that
/// takes Chrome's buttons to the next row of pixels: 184, 233, 281.
#[test]
fn what_is_in_a_sounds_row_stands_under_its_line() {
    let mut s = opened(420, 720, ADMIN, "owner", Pane::Sounds);
    reread_sounds(&mut s, &["b1", "b2", "b3"], true);
    let f = s.sheet_frame();
    let play = |id: &str| f.rect(&Hit::Act(Act::PlaySound(id.into()))).unwrap().0.y;
    assert_eq!(["b1", "b2", "b3"].map(play), [184, 233, 281]);
}
