use super::dialog::Laid;
use super::*;
use crate::Rect;
use crate::chat_ops::card::{Piece, foot};
use crate::chat_ops::sheet::Scope;
use crate::language::{Locale, sign_in};
use crate::settings_frame::Scroller;
use stellarr_client::{
    Channel,
    chat_ops::servers::import::{Reply, Report},
};
use stellarr_ui::{motion::Reduce, paint::Surface};

/// Three text channels, "Przy ognisku" for talking and whose messages nobody
/// may copy, and then as many more as it takes.
fn preview(n: usize) -> Preview {
    let names = ["ogólny", "pomoc", "Przy ognisku"];
    Preview {
        name: "Klub Nocny".into(),
        restricted_channels: 1,
        message_content: true,
        sections: vec![Channel {
            id: "9".into(),
            name: "Spotkania".into(),
        }],
        channels: (0..n)
            .map(|i| Entry {
                id: (10 + i).to_string(),
                name: names
                    .get(i)
                    .map_or_else(|| format!("kanał-{i}"), |s| s.to_string()),
                kind: if i == 2 { Kind::Voice } else { Kind::Text },
                section_id: (i > 0).then(|| "9".into()),
                has_own_messages: true,
                can_copy_history: i != 2,
            })
            .collect(),
    }
}
fn catalog(names: &[&str]) -> View {
    let server = |(i, name): (usize, &&str)| Channel {
        id: (5 + i).to_string(),
        name: (*name).into(),
    };
    View::Sources(Catalog {
        servers: names.iter().enumerate().map(server).collect(),
        install_url: "https://discord.com/oauth2/authorize?client_id=5".into(),
    })
}
fn job(state: State) -> Status {
    Status {
        id: "praca".into(),
        state,
        name: "Klub Nocny".into(),
        server_id: Some("41".into()),
        total_sources: Some(4),
        completed_sources: 1,
        channels_imported: 2,
        sections_imported: 1,
        history_requested: true,
        pending_attachments: 0,
        report: None,
        error: None,
    }
}
fn missing_files(state: State) -> Status {
    Status {
        report: Some(Report {
            messages: 23,
            skipped_messages: 2,
            messages_missing_attachments: 1,
        }),
        pending_attachments: 1,
        ..job(state)
    }
}
fn wizard(c: &ChatScene) -> &Wizard {
    c.tools.import.as_deref().unwrap()
}
fn laid(c: &ChatScene) -> Laid {
    c.import_laid().unwrap()
}
fn has(c: &ChatScene, hit: Hit) -> bool {
    laid(c).card.find(&hit).is_some()
}
fn works(c: &ChatScene, hit: Hit) -> bool {
    laid(c).card.find(&hit).is_some_and(|stop| !stop.off)
}
fn place(c: &ChatScene, hit: Hit) -> Rect {
    laid(c).card.find(&hit).unwrap().at
}
fn key(c: &mut ChatScene, key: Key) {
    c.event(Event::Key(key), 0);
}
fn write(c: &mut ChatScene, text: &str) {
    c.event(Event::Text(text.into()), 0);
}
/// Scrolls to a control and clicks it.
fn click(c: &mut ChatScene, hit: Hit) {
    let all = laid(c);
    let stop = all.card.find(&hit).unwrap_or_else(|| panic!("no {hit:?}"));
    assert!(!stop.off, "{hit:?} is off");
    let stops = &all.card.stops;
    let k = stops.iter().position(|s| s.hit == hit).unwrap();
    assert!(c.import_focus(k));
    let at = place(c, hit);
    c.event(Event::Move(at.x + 8, at.y + at.height as i32 / 2), 0);
    c.event(Event::Down, 0);
    c.event(Event::Up, 0);
}
/// What the scene asked the server for, without a word of the token.
fn asked(c: &mut ChatScene) -> Task {
    let action = c.take_action();
    assert!(!format!("{action:?}").contains("dummy"));
    let Some(Action::Chat(0, Op::Servers(Request::Import(request)))) = action else {
        panic!("{action:?}")
    };
    request.task
}
fn reply(c: &mut ChatScene, result: Result<View, String>) {
    let v = servers::View::Import(Box::new(Reply {
        nonce: c.tools.nonce.clone(),
        result,
    }));
    assert!(c.accepts_server_reply(0, &v, 100));
    c.chat_result(0, ResultView::Servers(v));
}
fn window(width: u32, height: u32) -> ChatScene {
    sign_in(Locale::Pl);
    ChatScene::connected(
        width,
        height,
        "Stellarr".into(),
        "Ada".into(),
        vec!["ogólny".into()],
    )
}
fn opened(width: u32, height: u32) -> ChatScene {
    let mut c = window(width, height);
    c.open_discord_import();
    assert!(matches!(asked(&mut c), Task::Latest));
    reply(&mut c, Ok(View::Job(None)));
    c
}
/// Up to the choice of a server.
fn found(c: &mut ChatScene, names: &[&str]) {
    click(c, Hit::Token);
    assert!(c.typing() && c.block_talk());
    write(c, "dummy.secret");
    key(c, Key::Enter);
    assert!(matches!(asked(c), Task::Servers));
    reply(c, Ok(catalog(names)));
}
/// Up to the choice of its channels.
fn chosen(c: &mut ChatScene, n: usize) {
    found(c, &["Klub Nocny"]);
    click(c, Hit::Next);
    assert!(matches!(asked(c), Task::Preview(id) if id == "5"));
    reply(c, Ok(View::Preview(preview(n))));
}
fn failed(c: &mut ChatScene) {
    c.open_discord_import();
    asked(c);
    reply(c, Ok(View::Job(Some(job(State::Failed)))));
}

#[test]
fn a_whole_import_from_the_token_to_the_new_server() {
    let mut c = opened(1440, 900);
    assert!(!works(&c, Hit::Next));
    chosen(&mut c, 3);
    assert_eq!(wizard(&c).name.body, "Klub Nocny");
    // The name takes a letter that talks, and the button nothing.
    click(&mut c, Hit::Name);
    assert!(c.typing() && !c.block_talk());
    // Nothing is chosen for the person: neither channels nor messages.
    assert!(!works(&c, Hit::Next));
    click(&mut c, Hit::All);
    click(&mut c, Hit::Kept(Kept::All));
    // One of them may not be read, which stops it until it is let go.
    assert!(!works(&c, Hit::Next));
    click(&mut c, Hit::Channel(2));
    // A browser's boxes and their labels keep the arrow, buttons the hand.
    assert_eq!(c.cursor(), crate::Cursor::Default);
    c.event(
        Event::Move(place(&c, Hit::All).x + 4, place(&c, Hit::All).y + 4),
        0,
    );
    assert_eq!(c.cursor(), crate::Cursor::Pointer);
    click(&mut c, Hit::Next);
    assert!(wizard(&c).step == Step::Review && c.take_action().is_none());
    click(&mut c, Hit::Next);
    let Task::Start(id, plan) = asked(&mut c) else {
        panic!()
    };
    assert_eq!(plan.channel_ids, ["10", "11"]);
    assert!(plan.include_threads && plan.history == History::All);

    // No answer at all: it may run all the same, so it is asked about at
    // once, and the token is gone.
    reply(&mut c, Err(String::new()));
    assert!(wizard(&c).secret.is_empty() && !has(&c, Hit::Next));
    assert!(matches!(c.poll_import(100), Some((0, Op::Servers(_)))));
    reply(&mut c, Ok(View::Job(Some(job(State::Running)))));
    assert!(c.poll_import(1599).is_none() && c.poll_import(1600).is_some());
    reply(&mut c, Ok(View::Job(Some(job(State::Completed)))));
    assert!(c.poll_import(u64::MAX).is_none());

    // It opens once the server list has it, also from the messages side,
    // which gives way to the server.
    c.social.open = true;
    assert!(!works(&c, Hit::Open));
    c.import_destination(Some(3));
    click(&mut c, Hit::Open);
    assert!(matches!(c.take_action(), Some(Action::Server(3))));
    assert!(!c.importing() && !c.social.open);
    assert_eq!(id.len(), new_message_id().len());
}
#[test]
fn an_import_goes_on_where_it_was_left() {
    let mut c = opened(1280, 800);
    chosen(&mut c, 2);
    click(&mut c, Hit::All);
    click(&mut c, Hit::Kept(Kept::Structure));
    click(&mut c, Hit::Next);
    click(&mut c, Hit::Next);
    let Task::Start(id, _) = asked(&mut c) else {
        panic!()
    };
    // Nothing closes it while the request is on its way.
    key(&mut c, Key::Escape);
    assert!(c.importing());
    let running = Status {
        id: id.clone(),
        ..job(State::Running)
    };
    reply(&mut c, Ok(View::Job(Some(running))));
    key(&mut c, Key::Escape);
    assert!(!c.importing());

    c.open_discord_import();
    assert!(matches!(asked(&mut c), Task::Status(known) if known == id));
    // The server forgot it. After the fourth such answer in a row the import
    // begins again and says why.
    for n in 1..=4 {
        reply(&mut c, Err("missing".into()));
        if n < 4 {
            assert!(wizard(&c).step == Step::Progress);
            assert!(c.poll_import(u64::MAX).is_some());
        }
    }
    assert!(wizard(&c).step == Step::Connect);
    assert_eq!(wizard(&c).error, Some(web!("discordImport.jobMissing")));
    key(&mut c, Key::Escape);
    c.open_discord_import();
    assert!(matches!(asked(&mut c), Task::Latest));
}
#[test]
fn an_answer_to_a_closed_import_changes_nothing() {
    let mut c = opened(1280, 800);
    key(&mut c, Key::Escape);
    c.open_discord_import();
    asked(&mut c);
    let stale = servers::View::Import(Box::new(Reply {
        nonce: c.tools.nonce.clone(),
        result: Ok(View::Job(Some(job(State::Running)))),
    }));
    key(&mut c, Key::Escape);
    c.open_discord_import();
    c.chat_result(0, ResultView::Servers(stale));
    assert!(c.tools.busy && wizard(&c).job.is_none());
}
#[test]
fn the_first_back_returns_to_creating_a_server() {
    let mut c = opened(1280, 800);
    found(&mut c, &["Klub Nocny"]);
    click(&mut c, Hit::Back);
    assert!(wizard(&c).step == Step::Connect);
    click(&mut c, Hit::Back);
    assert!(!c.importing());
    assert!(matches!(c.sheet_target(), Some((Scope::NewServer, ..))));
}
#[test]
fn a_refused_token_stays_to_be_mended() {
    let mut c = opened(1280, 800);
    click(&mut c, Hit::Token);
    write(&mut c, "dummy");
    key(&mut c, Key::Enter);
    asked(&mut c);
    reply(&mut c, Err("discord-invalid-token".into()));
    assert_eq!(wizard(&c).error, Some(web!("discordImport.invalidToken")));
    assert_eq!(wizard(&c).secret.len(), 5);
    // It is still in the field, which neither shows it nor gives it back.
    key(&mut c, Key::SelectAll);
    key(&mut c, Key::Copy);
    assert!(c.take_action().is_none());
    write(&mut c, "x");
    assert_eq!(wizard(&c).secret.len(), 1);
    assert!(wizard(&c).error.is_none());
    assert!(c.rooms[0].draft.body.is_empty());
}
#[test]
fn a_server_is_chosen_from_a_list_that_a_refresh_keeps() {
    let mut c = opened(1280, 800);
    found(&mut c, &["Klub Nocny", "Pracownia"]);
    assert!(!works(&c, Hit::Next));
    click(&mut c, Hit::Source);
    assert!(wizard(&c).choices.is_open());
    // Escape closes the list and leaves the dialog.
    key(&mut c, Key::Escape);
    assert!(c.importing() && !wizard(&c).choices.is_open());
    click(&mut c, Hit::Source);
    for k in [Key::Down, Key::Down, Key::Enter] {
        key(&mut c, k);
    }
    assert_eq!(wizard(&c).source, "6");
    click(&mut c, Hit::Reload);
    asked(&mut c);
    reply(&mut c, Ok(catalog(&["Klub Nocny", "Pracownia", "Nowy"])));
    assert_eq!(wizard(&c).source, "6");
    click(&mut c, Hit::Reload);
    asked(&mut c);
    reply(&mut c, Ok(catalog(&["Klub Nocny"])));
    assert_eq!(wizard(&c).source, "5");
}
#[test]
fn what_the_search_leaves_is_chosen_and_let_go_together() {
    let mut c = opened(760, 700);
    chosen(&mut c, 5);
    click(&mut c, Hit::Search);
    write(&mut c, "KANAŁ");
    assert!(!has(&c, Hit::Channel(0)) && has(&c, Hit::Channel(4)));
    click(&mut c, Hit::All);
    let mut all: Vec<_> = wizard(&c).selected.iter().cloned().collect();
    all.sort();
    assert_eq!(all, ["13", "14"]);
    click(&mut c, Hit::Channel(4));
    click(&mut c, Hit::All);
    click(&mut c, Hit::All);
    assert!(wizard(&c).selected.is_empty());
}
#[test]
fn reading_the_history_again_keeps_the_rest() {
    let mut c = opened(1280, 800);
    found(&mut c, &["Klub Nocny"]);
    click(&mut c, Hit::Next);
    asked(&mut c);
    let mut shut = preview(3);
    shut.message_content = false;
    reply(&mut c, Ok(View::Preview(shut)));
    click(&mut c, Hit::All);
    click(&mut c, Hit::Name);
    key(&mut c, Key::End);
    write(&mut c, " 2");
    key(&mut c, Key::Undo);
    assert_eq!(wizard(&c).name.body, "Klub Nocny");
    key(&mut c, Key::Redo);
    assert!(!works(&c, Hit::Kept(Kept::All)));
    click(&mut c, Hit::Kept(Kept::Structure));
    click(&mut c, Hit::Access);
    assert!(matches!(asked(&mut c), Task::Preview(_)));
    reply(&mut c, Ok(View::Preview(preview(2))));
    let w = wizard(&c);
    // The channel that is gone is no longer chosen.
    assert!(w.step == Step::Channels && w.selected.len() == 2);
    assert_eq!(w.name.body, "Klub Nocny 2");
    assert!(w.kept == Some(Kept::Structure) && works(&c, Hit::Kept(Kept::All)));
}
#[test]
fn the_first_day_is_typed_or_picked() {
    let mut c = opened(1280, 800);
    chosen(&mut c, 2);
    click(&mut c, Hit::All);
    click(&mut c, Hit::Kept(Kept::Since));
    assert!(!works(&c, Hit::Next));
    click(&mut c, Hit::Day);
    write(&mut c, "30022024");
    // There is no such day.
    assert!(!works(&c, Hit::Next));
    for _ in 0..8 {
        key(&mut c, Key::Backspace);
    }
    write(&mut c, "29.02.2024");
    assert!(works(&c, Hit::Next));

    // The calendar opens on it. Escape closes the calendar alone.
    key(&mut c, Key::Down);
    assert!(wizard(&c).calendar.is_some());
    key(&mut c, Key::Escape);
    assert!(c.importing() && wizard(&c).calendar.is_none());
    click(&mut c, Hit::Calendar);
    key(&mut c, Key::Left);
    key(&mut c, Key::Enter);
    assert_eq!(wizard(&c).day, "28022024");
    assert!(wizard(&c).calendar.is_none() && wizard(&c).step == Step::Channels);

    // A press beside the calendar closes it, and the icon does not open it
    // again at once.
    click(&mut c, Hit::Calendar);
    c.event(Event::Down, 0);
    c.event(Event::Up, 0);
    assert!(wizard(&c).calendar.is_none());
    // Enter in the field sends the step.
    key(&mut c, Key::Enter);
    assert!(wizard(&c).step == Step::Review);
}
#[test]
fn a_failed_import_goes_on_with_a_new_token_or_is_given_up() {
    let mut c = window(1280, 800);
    failed(&mut c);
    assert!(!works(&c, Hit::Next));
    click(&mut c, Hit::Discard);
    assert!(matches!(asked(&mut c), Task::Discard(id) if id == "praca"));
    reply(&mut c, Ok(View::Discarded));
    assert!(wizard(&c).step == Step::Connect && c.discord_job.is_none());
    key(&mut c, Key::Escape);

    failed(&mut c);
    click(&mut c, Hit::Token);
    write(&mut c, "dummy");
    click(&mut c, Hit::Next);
    assert!(matches!(asked(&mut c), Task::Resume(id) if id == "praca"));
    reply(&mut c, Ok(View::Job(Some(job(State::Running)))));
    assert!(wizard(&c).secret.is_empty() && !has(&c, Hit::Token));
}
#[test]
fn missing_files_are_fetched_but_never_thrown_away() {
    let mut c = window(1280, 800);
    c.open_discord_import();
    asked(&mut c);
    reply(&mut c, Ok(View::Job(Some(missing_files(State::Completed)))));
    click(&mut c, Hit::Restore);
    assert!(wizard(&c).focus == Some(Hit::Token) && !works(&c, Hit::Next));
    write(&mut c, "dummy");
    // Back takes the token with it.
    click(&mut c, Hit::Back);
    assert!(wizard(&c).secret.is_empty() && has(&c, Hit::Restore));
    click(&mut c, Hit::Restore);
    write(&mut c, "dummy");
    key(&mut c, Key::Enter);
    assert!(matches!(asked(&mut c), Task::Resume(_)));
    reply(&mut c, Ok(View::Job(Some(missing_files(State::Failed)))));
    assert!(!has(&c, Hit::Discard) && has(&c, Hit::Open));
}
#[test]
fn a_bar_without_a_known_end_moves_there_and_back() {
    let mut c = window(1280, 800);
    c.open_discord_import();
    asked(&mut c);
    let early = Status {
        total_sources: None,
        ..job(State::Running)
    };
    reply(&mut c, Ok(View::Job(Some(early))));
    fn endless(pieces: &[Piece<Hit>]) -> Option<Rect> {
        pieces.iter().find_map(|piece| match piece {
            Piece::Bar(r, _, 0) => Some(*r),
            Piece::Scroll(_, inner) | Piece::Group(_, _, inner) => endless(inner),
            _ => None,
        })
    }
    let bar = endless(&laid(&c).card.pieces).unwrap();
    let mut s = Surface::recorder(1280, 800);
    let mut at = |now| {
        s.frame(now, Reduce::Off);
        s.reset();
        c.draw(&mut s);
        // The card itself is still coming in.
        if now == 0 {
            return 0;
        }
        let all = s.commands().iter();
        let block = |r: &Rect| (r.width, r.height) == (bar.width / 5, bar.height);
        let r = all.map(|c| c.rect).find(block).unwrap();
        assert!(s.next_frame().is_some());
        r.x - bar.x
    };
    let far = (bar.width - bar.width / 5) as i32;
    // The way there takes 1.25 s, and so does the way back.
    assert_eq!(at(0), 0);
    for (now, x) in [(2500, 0), (3125, far / 2), (3750, far), (4375, far / 2)] {
        let found = at(now);
        assert!((found - x).abs() <= far / 20, "{now}: {found}");
    }
}
#[test]
fn a_lost_question_about_the_job_can_be_asked_at_once() {
    let mut c = window(1280, 800);
    c.open_discord_import();
    asked(&mut c);
    reply(&mut c, Ok(View::Job(Some(job(State::Running)))));
    assert!(!has(&c, Hit::Retry));
    assert!(c.poll_import(5000).is_some());
    reply(&mut c, Err("unavailable".into()));
    click(&mut c, Hit::Retry);
    assert!(matches!(asked(&mut c), Task::Status(_)));
}
#[test]
fn the_card_stands_in_the_middle_and_fills_only_a_phone() {
    for (w, h) in [(1440, 900), (1000, 500), (760, 700), (600, 700)] {
        let mut c = opened(w, h);
        chosen(&mut c, 40);
        let at = laid(&c).card.at;
        assert_eq!(at.width, (w - 48).min(720), "{w}");
        let left = at.x;
        let right = w as i32 - at.x - at.width as i32;
        assert!((left - right).abs() <= 1, "{w}: {at:?}");
        let above = at.y;
        let below = h as i32 - at.y - at.height as i32;
        assert!((above - below).abs() <= 1 && above >= 24, "{h}: {at:?}");
    }
    let mut c = opened(390, 700);
    chosen(&mut c, 40);
    let at = laid(&c).card.at;
    assert_eq!((at.x, at.y, at.width, at.height), (0, 0, 390, 676));
}
/// Where the web's card starts and how high it is on every step at 1440 by
/// 900, measured on its pictures of the same data.
#[test]
fn every_step_stands_where_the_webs_does() {
    let stands = |c: &ChatScene| {
        let at = laid(c).card.at;
        (at.y, at.height)
    };
    let mut c = opened(1440, 900);
    assert_eq!(stands(&c), (248, 404));
    click(&mut c, Hit::Token);
    write(&mut c, "dummy");
    key(&mut c, Key::Enter);
    asked(&mut c);
    reply(&mut c, Err("discord-invalid-token".into()));
    assert_eq!(stands(&c), (230, 440));
    let mut c = opened(1440, 900);
    found(&mut c, &["Klub Nocny", "Warsztat i dłuższa nazwa serwera"]);
    assert_eq!(stands(&c), (244, 412));
    let mut c = opened(1440, 900);
    found(&mut c, &[]);
    assert_eq!(stands(&c), (269, 362));
    let mut c = opened(1440, 900);
    chosen(&mut c, 8);
    assert_eq!(stands(&c), (75, 750));

    let of = |state, files: u64, change: &dyn Fn(&mut Status)| {
        let mut c = window(1440, 900);
        c.open_discord_import();
        asked(&mut c);
        let mut job = Status {
            total_sources: Some(40),
            completed_sources: 17,
            pending_attachments: files,
            ..missing_files(state)
        };
        change(&mut job);
        reply(&mut c, Ok(View::Job(Some(job))));
        c
    };
    let begun = |job: &mut Status| job.report = None;
    let running = of(State::Running, 0, &begun);
    assert_eq!(stands(&running), (280, 340));
    assert_eq!(stands(&of(State::Running, 1204, &|_| {})), (294, 312));
    let failed = of(State::Failed, 0, &|job| {
        job.report = None;
        job.error = Some("discord-interrupted".into());
    });
    assert_eq!(stands(&failed), (261, 378));
    assert_eq!(stands(&of(State::Completed, 0, &|_| {})), (258, 384));
    let plain = of(State::Completed, 0, &|job| job.history_requested = false);
    assert_eq!(stands(&plain), (271, 358));
    let mut files = of(State::Completed, 1204, &|_| {});
    assert_eq!(stands(&files), (198, 504));
    click(&mut files, Hit::Restore);
    assert_eq!(stands(&files), (268, 364));
}
#[test]
fn the_way_out_is_a_fingers_size_on_a_phone() {
    for (w, side, head) in [(390, 44, 81), (767, 44, 81), (768, 36, 73), (1440, 36, 73)] {
        let c = opened(w, 900);
        let (card, cross) = (laid(&c).card, place(&c, Hit::Close));
        assert_eq!((cross.width, cross.height), (side, side), "{w}");
        assert_eq!(card.view.y - card.at.y - 1, head, "{w}");
        assert_eq!(cross.y - card.at.y, 19, "{w}");
    }
}
#[test]
fn channels_and_history_share_a_row_only_where_there_is_room() {
    let mut c = opened(701, 900);
    chosen(&mut c, 3);
    let (list, kept) = (place(&c, Hit::Channel(2)), place(&c, Hit::Kept(Kept::All)));
    assert!(kept.x > list.x + list.width as i32 && kept.y < list.y);
    // The line between them starts beside the heading, below its top.
    fn line(pieces: &[Piece<Hit>]) -> Option<Rect> {
        pieces.iter().find_map(|piece| match piece {
            Piece::Rule(r, _) if r.width == 1 => Some(*r),
            Piece::Scroll(_, inner) | Piece::Group(_, _, inner) => line(inner),
            _ => None,
        })
    }
    let card = laid(&c).card;
    let words = card.words();
    let heading = words.iter().find(|w| w.1 == web!("discordImport.history"));
    let (heading, line) = (heading.unwrap().0, line(&card.pieces).unwrap());
    assert!(line.y >= heading + 8 && line.y <= heading + 14);
    assert!(line.x > list.x + list.width as i32 && line.x < kept.x);
    let mut c = opened(700, 900);
    chosen(&mut c, 3);
    let (list, kept) = (place(&c, Hit::Channel(2)), place(&c, Hit::Kept(Kept::All)));
    assert!(kept.x < list.x && kept.y > list.y + list.height as i32);
}
#[test]
fn the_keyboard_shows_every_channel_and_the_wheel_scrolls_what_it_is_over() {
    let mut c = opened(390, 700);
    chosen(&mut c, 40);
    let last = Hit::Channel(39);
    for _ in 0..200 {
        c.event(Event::Tab { reverse: false }, 0);
        if wizard(&c).focus == Some(last) {
            break;
        }
    }
    let (all, at) = (laid(&c), place(&c, last));
    let list = all.list;
    assert!(wizard(&c).focus == Some(last));
    assert!(at.y >= list.y && at.y + at.height as i32 <= list.y + list.height as i32);
    let view = all.card.view;
    assert!(at.y >= view.y && at.y + at.height as i32 <= view.y + view.height as i32);
    write(&mut c, " ");
    assert!(wizard(&c).selected.contains("49"));

    let (down, body) = (wizard(&c).list, wizard(&c).scroll);
    c.event(Event::Move(at.x + 20, at.y + 5), 0);
    c.event(Event::Scroll(-60), 0);
    assert_eq!((wizard(&c).list, wizard(&c).scroll), (down - 60, body));
    key(&mut c, Key::Down);
    assert_eq!((wizard(&c).list, wizard(&c).scroll), (down - 20, body));
    c.event(Event::Scroll(-40), 0);
    // A row that is scrolled out of the list takes no press.
    let over = |i: &usize| place(&c, Hit::Channel(*i)).y + 15 < list.y;
    let gone = Hit::Channel((0..39).rev().find(over).unwrap());
    let at = place(&c, gone);
    c.event(Event::Move(at.x + 8, at.y + 15), 0);
    c.event(Event::Down, 0);
    assert!(wizard(&c).pressed != Some(gone));
}
#[test]
fn each_scrollbar_drags_its_own_part_and_only_where_it_is_seen() {
    let drag = |c: &mut ChatScene, what| {
        let thumb = laid(c).card.bar(what).unwrap().thumb();
        let (x, y) = (thumb.x + 4, thumb.y + 4);
        c.event(Event::Move(x, y), 0);
        c.event(Event::Down, 0);
        c.event(Event::Move(x - 40, y + 30), 0);
        c.event(Event::Up, 0);
        c.event(Event::Move(x - 40, y + 90), 0);
        (wizard(c).list, wizard(c).scroll)
    };
    let mut c = opened(390, 844);
    chosen(&mut c, 40);
    let (list, step) = drag(&mut c, Scroller::List);
    assert!(list > 0 && step == 0);
    let (after, step) = drag(&mut c, Scroller::Pane);
    assert!(after == list && step > 0);
    // In a lower window the list goes on under the foot, where a press is
    // not for its scrollbar.
    let under = |c: &ChatScene| {
        let card = laid(c).card;
        let (track, end) = (card.bar(Scroller::List).unwrap().track(), foot(card.view));
        (track.y < end && foot(track) > end + 12).then_some((track.x + 4, end + 10))
    };
    let low = (400..844).step_by(20).find_map(|h| {
        let mut c = opened(390, h);
        chosen(&mut c, 40);
        under(&c).map(|at| (c, at))
    });
    let (mut c, (x, y)) = low.expect("a window with the list under its foot");
    c.event(Event::Move(x, y), 0);
    c.event(Event::Down, 0);
    c.event(Event::Move(x, y + 5), 0);
    assert_eq!(wizard(&c).list, 0);
}
#[test]
fn how_much_history_is_one_choice_for_the_keyboard() {
    let mut c = opened(1280, 800);
    chosen(&mut c, 1);
    click(&mut c, Hit::Channel(0));
    c.event(Event::Tab { reverse: false }, 0);
    // None is chosen, and Tab still comes to them.
    assert!(wizard(&c).focus == Some(Hit::Kept(Kept::Structure)));
    key(&mut c, Key::Down);
    assert!(wizard(&c).kept == Some(Kept::All));
    c.event(Event::Tab { reverse: false }, 0);
    assert!(wizard(&c).focus == Some(Hit::Threads));
    c.event(Event::Tab { reverse: true }, 0);
    assert!(wizard(&c).focus == Some(Hit::Kept(Kept::All)));
}
#[test]
fn a_screen_reader_never_hears_the_token() {
    let mut c = opened(1280, 800);
    click(&mut c, Hit::Token);
    write(&mut c, "dummy.secret");
    let tree = crate::accessibility::Snapshot::new(1., None, Some(&c));
    let all: Vec<_> = tree.items.iter().map(|i| &i.node).collect();
    assert!(!format!("{all:?}").contains("dummy"));
    let role = accesskit::Role::PasswordInput;
    assert!(all.iter().any(|node| node.role() == role));
}
#[test]
fn a_reader_hears_how_to_get_the_token_before_its_field() {
    let mut c = opened(1280, 800);
    let mut read = || {
        let tree = crate::accessibility::Snapshot::new(1., None, Some(&c));
        let words = |node: &accesskit::Node| node.label().or(node.value()).map(str::to_owned);
        let all = tree.items.iter().filter_map(|i| words(&i.node));
        let all: Vec<_> = all.collect();
        c.tools.import.as_mut().unwrap().error = Some("Odmowa");
        all
    };
    let expected = [
        web!("common.close"),
        web!("discordImport.connect"),
        web!("discordImport.portal"),
        web!("discordImport.botHelp"),
        web!("discordImport.botHistoryHelp"),
        web!("discordImport.token"),
        web!("discordImport.back"),
    ];
    let all = read();
    let from = all.iter().position(|w| w == expected[0]).unwrap();
    assert_eq!(all[from..from + expected.len()], expected);
    // What was refused is written there and told at once, not both.
    assert_eq!(read().iter().filter(|w| *w == "Odmowa").count(), 1);
}
#[test]
#[ignore = "a measurement, printed"]
fn preview_cost() {
    let mut c = opened(1280, 800);
    chosen(&mut c, 500);
    click(&mut c, Hit::All);
    let mut s = crate::Surface::new(1280, 800);
    let mut samples = vec![];
    for i in 0..110 {
        let from = std::time::Instant::now();
        key(&mut c, Key::Enter);
        c.draw(&mut s);
        if i >= 10 {
            samples.push(from.elapsed().as_micros())
        }
    }
    samples.sort_unstable();
    println!(
        "500 channels chosen at once and drawn, microseconds: p50 {} p95 {} max {}",
        samples[49], samples[94], samples[99]
    )
}

#[test]
fn its_buttons_and_the_rows_they_stand_in_grow_for_a_finger() {
    let mut c = opened(1440, 900);
    chosen(&mut c, 3);
    for (touch, high) in [(false, 36), (true, 44)] {
        c.pointer_coarse(touch);
        for hit in [Hit::All, Hit::Next] {
            assert_eq!(place(&c, hit).height, high);
        }
        let under = foot(laid(&c).card.at) - foot(place(&c, Hit::Next));
        assert!((18..=20).contains(&under), "{under}");
    }
}

#[test]
fn a_second_press_takes_the_whole_token() {
    let mut c = opened(1440, 900);
    click(&mut c, Hit::Token);
    write(&mut c, "dummy.secret");
    click(&mut c, Hit::Token);
    assert!(wizard(&c).picked);
    write(&mut c, "x");
    assert_eq!(wizard(&c).secret.len(), 1);
}
