use super::reader::ThreadBox;
use super::*;
use crate::chat_ops::PollPart;
pub(super) fn scene(w: u32, h: u32) -> ChatScene {
    let mut c = ChatScene::connected(
        w,
        h,
        "Klub Nocny".into(),
        "Ada Nowak".into(),
        ["ogólny", "nocne-wypady", "fotografia", "giełda-sprzętu"]
            .map(String::from)
            .to_vec(),
    );
    c.channels(vec![(String::new(), "Tekstowe".into()); 4]);
    c.composer_permissions(
        [
            "manageChannels",
            "moderateMembers",
            "sendMessages",
            "attachFiles",
            "addReactions",
            "viewChannel",
            "connect",
        ]
        .map(String::from)
        .to_vec(),
    );
    let names = [
        "Ada Nowak",
        "Emil Polak",
        "Mira Lis",
        "Norbert Rak",
        "Stefan Król",
        "Zofia Kot",
    ];
    let users = names
        .iter()
        .enumerate()
        .map(|(i, name)| stellarr_client::Member {
            id: format!("00000000-0000-4000-8000-{:012}", i + 1),
            username: ["ada", "emil", "mira", "norbert", "stefan", "zofia"][i].into(),
            display_name: name.to_string(),
            presence: ["online", "idle", "dnd", "online", "offline", "offline"][i].into(),
            ..Default::default()
        })
        .collect::<Vec<_>>();
    c.me_id(users[0].id.clone());
    c.roster_members(&users);
    let mut v = stellarr_client::voice::fixture();
    v.members.clear();
    use stellarr_client::chat_ops::admin::{Room, access::Section, order::Layout};
    let sections = ["Spotkania", "Warsztat", "Archiwum"]
        .iter()
        .enumerate()
        .map(|(i, name)| Section {
            id: format!("00000000-0000-4000-a000-{i:012}"),
            name: name.to_string(),
        })
        .collect::<Vec<_>>();
    let rooms = [
        "ogólny",
        "nocne-wypady",
        "fotografia",
        "giełda-sprzętu",
        "Przy ognisku",
        "Planowanie",
    ]
    .iter()
    .enumerate()
    .map(|(i, name)| Room {
        id: format!("00000000-0000-4000-9000-{i:012}"),
        name: name.to_string(),
        section_id: Some(sections[[0, 0, 1, 1, 0, 1][i]].id.clone()),
        kind: if i < 4 { "text".into() } else { "voice".into() },
        topic: String::new(),
        user_limit: 0,
    })
    .collect::<Vec<_>>();
    v.members.insert(
        rooms[4].id.clone(),
        users[2..4]
            .iter()
            .enumerate()
            .map(|(i, m)| stellarr_client::voice::Member {
                user_id: m.id.clone(),
                display_name: m.display_name.clone(),
                muted: i == 1,
                ..Default::default()
            })
            .collect(),
    );
    c.voice = Some(v);
    let ids = rooms
        .iter()
        .take(4)
        .map(|r| r.id.clone())
        .collect::<Vec<_>>();
    c.navigation(std::sync::Arc::new(Layout { rooms, sections }), &ids);
    c
}
pub(super) fn rows(count: usize) -> Vec<Wire> {
    (0..count)
        .map(|i| {
            let mut m = Wire {
                id: i.to_string(),
                content: [
                    "Kto idzie dziś na nocny spacer?",
                    "Ja! Spotkajmy się o 20:30.",
                    "Do zobaczenia przy bramie!",
                ][i % 3]
                    .into(),
                created_at: format!("2026-12-19T17:4{}:00Z", i % 3),
                ..Default::default()
            };
            m.author.display_name = ["Ada Nowak", "Emil Polak", "Mira Lis"][i % 3].into();
            m.author.id = format!("00000000-0000-4000-8000-{:012}", i % 3 + 1);
            if i > 0 {
                m.reply_to = Some(stellarr_client::Quote {
                    id: "0".into(),
                    author_name: "Ada Nowak".into(),
                    preview: "Kto idzie dziś na nocny spacer?".into(),
                })
            }
            m
        })
        .collect()
}
/// The thread read, with the keyboard in its field, as after a press there.
pub(super) fn load(c: &mut ChatScene, expanded: bool, count: usize) {
    c.open_thread(0, "0".into(), expanded);
    let Some(Action::Lookup(0, token, Some(Op::Thread(id)))) = c.take_action() else {
        panic!()
    };
    c.lookup_result(0, token, ResultView::Thread(id, rows(count)));
    c.thread_field_focus()
}
/// Goes on with Tab until the keyboard is on `stop`.
fn tab_to(c: &mut ChatScene, reverse: bool, stop: Hit) {
    for _ in 0..99 {
        c.event(Event::Tab { reverse }, 0);
        if c.panel.stop == Some(stop) {
            return;
        }
    }
    panic!("Tab does not come to {stop:?}")
}
#[test]
fn replies_stay_on_root_and_leave_channel_draft_alone() {
    let mut c = scene(1440, 900);
    c.rooms[0].draft.insert("channel");
    load(&mut c, false, 3);
    assert_eq!(c.panel_rect().width, THREAD_WIDTH);
    for text in ["first", "second"] {
        c.event(Event::Text(text.into()), 0);
        c.event(Event::Key(Key::Enter), 0);
        assert!(
            matches!(c.take_action(),Some(Action::Reply(0,id,content)) if id=="0"&&content==text)
        );
        c.finish_send(0, None);
        assert_eq!(c.room().draft.body, "channel");
    }
    // Shift+Tab goes from the field through the plus and the messages to
    // expand.
    tab_to(&mut c, true, Hit::Expand);
    c.event(Event::Key(Key::Enter), 0);
    assert!(c.panel_rect().width > PANEL_WIDTH);
    c.event(Event::Text("retry".into()), 0);
    c.event(Event::Key(Key::Enter), 0);
    c.close_channel_panel();
    c.finish_send(0, Some("offline"));
    load(&mut c, false, 3);
    assert_eq!(c.threads.drafts[&(0, "0".into())].body, "retry");
    assert_eq!(c.panel_rect().width, THREAD_WIDTH);
    c.thread_changed(0, ThreadChange::Removed("0".into()));
    assert!(!c.panel.open && c.has_drafts());
}
#[test]
fn a_name_typed_in_a_thread_offers_people_over_its_field() {
    for (w, h) in [(1440, 900), (420, 800)] {
        let mut c = scene(w, h);
        c.mention_members(&[stellarr_client::Member {
            id: "mira".into(),
            username: "mira".into(),
            display_name: "Mira Lis".into(),
            ..Default::default()
        }]);
        c.rooms[0].draft.insert("@m");
        load(&mut c, false, 3);
        c.event(Event::Text("@".into()), 0);
        assert!(c.suggesting());
        let field = c.thread_box(c.thread_rect()).frame;
        let card = c.suggestion_rect();
        assert_eq!(card.y + card.height as i32, field.y - 7);
        // The press takes the row, not the message under the list.
        c.event(Event::Move(card.x + 40, card.y + 20), 0);
        c.event(Event::Down, 0);
        c.event(Event::Up, 0);
        assert_eq!(c.threads.drafts[&(0, "0".into())].body, "@mira ");
        assert_eq!(c.room().draft.body, "@m");
        assert!(!c.suggesting() && c.thread_field_keys());
        c.event(Event::Text("@l".into()), 0);
        c.event(Event::Key(Key::Enter), 0);
        assert_eq!(c.threads.drafts[&(0, "0".into())].body, "@mira @mira ");
        assert!(c.take_action().is_none());
    }
}
#[test]
fn a_thread_of_another_channel_opens_there_and_revocation_discards_results() {
    let mut c = scene(1440, 900);
    c.channel_threads(1, threads(&[("0", 2)]));
    c.toggle_threads(1);
    assert_eq!((c.active, c.listed_threads(1)), (0, 1));
    c.choose_thread(1, 0);
    assert!(matches!(c.take_action(), Some(Action::Select(1))));
    assert_eq!(c.active, 1);
    // Its read goes out once the channel is there, and only once.
    assert!(c.shows_thread(1, "0") == Some(false) && !c.panel.open);
    let Some(Action::Lookup(1, token, Some(Op::Thread(id)))) = c.thread_read_due() else {
        panic!()
    };
    assert!(c.thread_read_due().is_none());
    c.lookup_result(1, token, ResultView::Thread(id, rows(3)));
    c.thread_field_focus();
    c.event(Event::Text("private".into()), 0);
    c.shell.order = vec![0];
    c.retain_threads();
    c.channel_threads(1, threads(&[("0", 2)]));
    assert!(c.threads.of(1).is_empty() && c.listed_threads(1) == 0);
    assert!(!c.panel.open);
    // What was written there waits for the channel to come back.
    assert_eq!(c.threads.drafts[&(1, "0".into())].body, "private");
}
/// Threads as the server lists them, by id and replies, the last one
/// answered first.
pub(super) fn threads(list: &[(&str, u32)]) -> Vec<Thread> {
    let mut out = vec![];
    for (id, replies) in list.iter().rev() {
        for n in 0..*replies {
            let root = stellarr_client::Quote {
                id: id.to_string(),
                author_name: "Ada Nowak".into(),
                preview: format!("Wątek {id}"),
            };
            let at = format!("2026-12-19T17:{:02}:{n:02}Z", out.len());
            Thread::count_reply(&mut out, root, at);
        }
    }
    out
}
fn listed(c: &ChatScene, i: usize) -> Vec<(&str, u32)> {
    let of = c.threads.of(i).iter();
    of.map(|t| (t.root.id.as_str(), t.reply_count)).collect()
}
#[test]
fn a_channels_threads_follow_what_happens_in_it() {
    let mut c = scene(1440, 900);
    let reply = |id: &str, at: &str| {
        let root = threads(&[(id, 1)]).remove(0).root;
        ThreadChange::Reply(root, format!("2026-12-20T{at}:00Z"))
    };
    // The answer still to come counts this one.
    c.thread_changed(0, reply("b", "09:00"));
    assert!(listed(&c, 0).is_empty());
    c.channel_threads(0, threads(&[("a", 2), ("b", 1)]));
    c.channel_threads(1, vec![]);
    c.thread_changed(0, reply("b", "10:00"));
    c.thread_changed(1, reply("new", "10:00"));
    assert_eq!(listed(&c, 0), [("b", 2), ("a", 2)]);
    assert_eq!(listed(&c, 1), [("new", 1)]);
    // Other words matter only where the rail quotes them.
    c.thread_changed(0, ThreadChange::Edited("elsewhere".into()));
    assert!(c.threads.stale.is_empty());
    c.thread_changed(0, ThreadChange::Edited("a".into()));
    assert!(c.threads.stale.contains(&0));
    c.thread_changed(0, ThreadChange::Removed("a".into()));
    assert_eq!(listed(&c, 0), [("b", 2)]);
}
#[test]
fn the_rail_lists_open_channels_and_the_thread_the_room_shows() {
    let mut c = scene(1440, 900);
    c.channel_threads(0, threads(&[("0", 2), ("other", 1)]));
    let has = |c: &ChatScene, want: Control| c.controls().iter().any(|(at, _)| *at == want);
    // The toggle is there for channels with threads only.
    assert!(has(&c, ThreadList(0)) && !has(&c, ThreadList(1)));
    assert_eq!(c.listed_threads(0), 0);
    // A thread opened from its message opens its list once it was read.
    c.open_thread(0, "0".into(), false);
    assert!(c.listed_threads(0) == 0 && !c.in_thread());
    let Some(Action::Lookup(0, token, Some(Op::Thread(id)))) = c.take_action() else {
        panic!()
    };
    c.lookup_result(0, token, ResultView::Thread(id, rows(3)));
    assert!(c.listed_threads(0) == 2 && c.in_thread());
    // The keyboard stays on a thread that a reply to another one moves.
    c.focus.focused = Some(ThreadRow(0, 0));
    let root = c.threads.of(0)[1].root.clone();
    c.thread_changed(0, ThreadChange::Reply(root, "2026-12-20T10:00:00Z".into()));
    assert_eq!(c.focus.focused, Some(ThreadRow(0, 1)));
    // The channel's own row leads back out of the thread.
    c.focus.focused = Some(Channel(0));
    c.activate(Channel(0));
    assert!(!c.in_thread() && c.listed_threads(0) == 0);
}
#[test]
fn stale_refresh_does_not_restore_deleted_rows_and_anchor_survives_append() {
    let mut c = scene(320, 700);
    load(&mut c, true, 70);
    c.event(Event::Key(Key::PageUp), 0);
    let offset = |c: &ChatScene| c.panel.reader.as_ref().unwrap().timeline.offset();
    let before = offset(&c);
    c.thread_result(ResultView::Thread("0".into(), rows(71)));
    assert_eq!(offset(&c), before);
    c.panel.request(0, Some(Op::Thread("0".into())));
    c.thread_changed(0, ThreadChange::Removed("60".into()));
    c.lookup_result(0, c.panel.token, ResultView::Thread("0".into(), rows(71)));
    assert_eq!(c.panel.reader.as_ref().unwrap().rows.len(), 70)
}
#[test]
#[ignore = "writes synthetic previews to STELLARR_PREVIEW_DIR and times reader layout"]
fn preview_threads() {
    use std::{io::Write, time::Instant};
    let out = std::path::PathBuf::from(std::env::var_os("STELLARR_PREVIEW_DIR").unwrap());
    for (w, h, expanded) in [
        (320, 700, true),
        (680, 700, true),
        (1440, 900, true),
        (1440, 900, false),
    ] {
        let mut c = scene(w, h);
        let posts = rich_rows(3).into_iter().map(Arc::new).collect::<Vec<_>>();
        c.snapshot(
            0,
            posts.iter().map(|m| Message {
                raw: Some(m),
                id: &m.id,
                name: &m.author.display_name,
                author_id: &m.author.id,
                created_at: &m.created_at,
                own: m.id == "0",
                edited: false,
                likes: 0,
                liked: false,
                reply: m.reply_to.as_ref().map(|q| q.preview.as_str()),
                content: &m.content,
            }),
            false,
        );
        load(&mut c, expanded, 3);
        c.thread_result(ResultView::Thread("0".into(), rich_rows(3)));
        c.channel_threads(0, threads(&[("0", 2)]));
        let mut surface = Surface::new(w, h);
        c.draw(&mut surface);
        let name = if expanded {
            w.to_string()
        } else {
            "dock".into()
        };
        let mut file = std::io::BufWriter::new(
            std::fs::File::create(out.join(format!("native-{name}.ppm"))).unwrap(),
        );
        write!(file, "P6\n{w} {h}\n255\n").unwrap();
        for p in surface.pixels().as_chunks::<4>().0 {
            file.write_all(&p[..3]).unwrap()
        }
        for (kind, fixture) in [
            ("plain", rows as fn(usize) -> Vec<Wire>),
            ("rich", rich_rows),
        ] {
            let mut samples = vec![];
            for i in 0..55 {
                let result = ResultView::Thread("0".into(), fixture(100));
                let start = Instant::now();
                c.thread_result(result);
                if i >= 5 {
                    samples.push(start.elapsed().as_micros())
                }
            }
            samples.sort();
            eprintln!(
                "{name}, 100 {kind} rows layout µs: p50 {} p95 {} max {}",
                samples[24], samples[47], samples[49]
            );
        }
    }
}

pub(super) fn click(c: &mut ChatScene, x: i32, y: i32) {
    for e in [Event::Move(x, y), Event::Down, Event::Up] {
        c.event(e, 0);
    }
}
#[test]
fn the_cursor_says_what_a_press_in_the_reader_does() {
    let mut c = scene(1440, 700);
    load(&mut c, false, 3);
    let r = c.thread_rect();
    let laid = c.thread_box(r);
    let at = |c: &mut ChatScene, x, y| {
        c.event(Event::Move(x, y), 0);
        c.cursor()
    };
    let (text, send) = (laid.text, laid.send);
    assert_eq!(at(&mut c, text.x + 4, text.y + 4), Cursor::Text);
    c.event(Event::Secondary, 0);
    assert!(c.field_menu.is_open());
    c.event(Event::Key(Key::Escape), 0);
    if let Some(send) = send {
        assert_eq!(at(&mut c, send.x + 4, send.y + 4), Cursor::Pointer);
    }
    let end = r.x + r.width as i32;
    assert_eq!(at(&mut c, end - 20, r.y + 25), Cursor::Pointer);
    // The title in the header leads nowhere, an author's name to the card.
    assert_eq!(at(&mut c, r.x + 20, r.y + 25), Cursor::Default);
    let [_, name] = c.thread_front().unwrap().author(1).unwrap();
    assert_eq!(at(&mut c, name.x + 4, name.y + 10), Cursor::Pointer);
    // Words can be selected, the first message's too.
    let front = c.thread_front().unwrap();
    let (x, y) = front.words(0);
    assert_eq!(at(&mut c, x + 4, y + 10), Cursor::Text);
}
#[test]
fn picker_and_formatting_route_only_to_the_reader() {
    for w in [320, 680, 1440] {
        let mut c = scene(w, 700);
        c.rooms[0].draft.insert("channel");
        load(&mut c, false, 3);
        let r = c.thread_rect();
        let tap = |c: &mut ChatScene, b: Rect| {
            click(c, b.x + b.width as i32 / 2, b.y + b.height as i32 / 2)
        };
        let slot = |laid: &ThreadBox, key| laid.slots.iter().find(|p| p.0 == key).map(|p| p.1);
        c.event(Event::Text("text".into()), 0);
        c.event(Event::Key(Key::SelectAll), 0);
        let laid = c.thread_box(r);
        if let Some(format) = slot(&laid, Control::Format) {
            tap(&mut c, format);
        } else {
            // Touch keeps formatting in the sheet behind the plus.
            tap(&mut c, laid.lead);
            find(&mut c, web!("composer.format"));
        }
        let bold = c.thread_format(&c.thread_box(r))[0].1;
        tap(&mut c, bold);
        assert_eq!(c.threads.drafts[&(0, "0".into())].body, "**text**");
        c.event(Event::Key(Key::End), 0);
        let emoji = slot(&c.thread_box(r), Control::Emoji).unwrap();
        tap(&mut c, emoji);
        assert!(c.emoji.is_open());
        c.channel_emoji(&[":wave:".into()]);
        c.event(Event::Key(Key::Enter), 0);
        assert_eq!(c.threads.drafts[&(0, "0".into())].body, "**text** :wave: ");
        assert_eq!(c.room().draft.body, "channel");
        assert!(c.ime_position().is_some_and(|(x, y)| r.contains(x, y)));
        let send = c.thread_box(r).send.unwrap();
        if w < 768 {
            // Beside a phone's sheet a press only closes it.
            tap(&mut c, send);
            assert!(!c.emoji.is_open());
            assert!(!matches!(c.take_action(), Some(Action::Reply(..))));
        }
        tap(&mut c, send);
        assert_eq!(
            c.take_action(),
            Some(Action::Reply(0, "0".into(), "**text** :wave:".into()))
        );
        // Words typed while the reply waits outlive it, as on the web.
        c.event(Event::Text(" more".into()), 0);
        c.finish_send(0, None);
        assert_eq!(c.threads.drafts[&(0, "0".into())].body, "more");
        click(&mut c, r.x + r.width as i32 - 20, r.y + 25);
        assert!(!c.panel.open);
    }
}
#[test]
fn closed_root_deletion_invalidates_old_request_and_leaves_draft_recoverable() {
    let mut c = scene(320, 700);
    let read = |c: &mut ChatScene| match c.take_action() {
        Some(Action::Lookup(0, token, Some(Op::Thread(_)))) => token,
        _ => panic!("the thread is read"),
    };
    load(&mut c, false, 3);
    c.event(Event::Text("draft".into()), 0);
    c.open_thread(0, "0".into(), false);
    let stale = read(&mut c);
    c.close_channel_panel();
    c.thread_changed(0, ThreadChange::Removed("0".into()));
    // The server lists nothing any more; the draft keeps its row in the rail.
    assert!(c.threads.of(0).is_empty() && c.thread_count(0) == 1);
    c.choose_thread(0, 0);
    let token = read(&mut c);
    c.lookup_result(0, stale, ResultView::Thread("0".into(), rows(3)));
    assert!(!c.panel.open);
    c.lookup_result(0, token, ResultView::Error("Brak dostępu do kanału."));
    assert!(c.panel.open && c.has_drafts());
    // Files waiting in the thread's field go with its draft.
    let file = stellarr_client::chat_ops::uploads::Source::Path("a.png".into());
    assert!(c.chips.add(thread_place(), file));
    let read = |c: &ChatScene, role: accesskit::Role| {
        let tree = crate::accessibility::Snapshot::new(1., None, Some(c));
        let mut items = tree.items.into_iter();
        items.find(|i| i.node.role() == role).unwrap().node
    };
    let why = read(&c, accesskit::Role::Alert);
    assert_eq!(why.label(), Some("Brak dostępu do kanału."));
    // The keyboard throws the draft away as a click does, once it is asked.
    tab_to(&mut c, false, Hit::Discard);
    c.event(Event::Key(Key::Enter), 0);
    assert!(c.has_drafts());
    c.event(Event::Key(Key::Enter), 0);
    assert!(!c.has_drafts() && !c.panel.open);
    assert!(c.chips.list(thread_place()).is_empty());
}
#[test]
fn a_connection_that_comes_back_reads_the_open_thread_again() {
    let mut c = scene(1440, 900);
    c.rooms[0].messages = fixture::messages(42, 1);
    c.rooms[0].messages.truncate(1);
    c.rooms[0].timeline = Timeline::new(&[Tall::px(70)], 600);
    for expanded in [false, true] {
        load(&mut c, expanded, 3);
        c.invalidate_threads();
        assert!(c.panel.reader.as_ref().unwrap().dirty);
        c.close_channel_panel();
    }
}

/// Chooses what the sheet behind the plus finds first by `name`.
fn find(c: &mut ChatScene, name: &str) {
    c.event(Event::Text(name.into()), 0);
    c.event(Event::Tab { reverse: false }, 0);
    c.event(Event::Key(Key::Enter), 0);
}
fn select(c: &mut ChatScene, n: usize) {
    for _ in 0..n {
        c.event(Event::Key(Key::Down), 0);
    }
    c.event(Event::Key(Key::Enter), 0);
}

/// The chips' ids from the uploads the scene asks for, in order.
fn attached(c: &mut ChatScene) -> Vec<u64> {
    c.take_uploads()
        .into_iter()
        .filter_map(|(_, op)| match op {
            Op::Attach(chip, _) => Some(chip),
            _ => None,
        })
        .collect()
}

fn thread_place() -> crate::composer::chips::Place {
    crate::composer::chips::Place {
        room: 0,
        thread: Some("0".into()),
    }
}

#[test]
fn thread_files_schedule_code_and_cancel_keep_their_destination() {
    use crate::composer::chips::uploaded;
    use stellarr_client::chat_ops::agenda::Request;
    let mut c = scene(320, 700);
    c.rooms[0].draft.insert("channel");
    load(&mut c, true, 3);
    c.event(Event::Text("sample".into()), 0);
    click(&mut c, 36, 655);
    find(&mut c, web!("composer.command.file.label"));
    assert_eq!(c.take_action(), Some(Action::Browse));
    // The picked files wait as the thread's chips, not the channel's.
    for name in ["one.png", "two.png"] {
        c.event(Event::Drop(name.into()), 0);
    }
    assert!(!c.tools.is_open());
    assert_eq!(c.chips.list(thread_place()).len(), 2);
    assert!(!c.chips.any(0));
    let ids = attached(&mut c);
    // Send waits for the files, then takes them as a reply to the root.
    c.event(Event::Key(Key::Enter), 0);
    assert!(c.take_action().is_none());
    for (n, id) in ids.iter().enumerate() {
        c.chat_result(0, uploaded(*id, &format!("f{n}")));
    }
    c.event(Event::Key(Key::Enter), 0);
    assert_eq!(
        c.take_action(),
        Some(Action::Files {
            room: 0,
            reply: Some("0".into()),
            content: "sample".into(),
            files: vec!["f0".into(), "f1".into()],
        })
    );
    // A refusal keeps the words and the files; a confirmed send takes both.
    c.finish_send(0, Some("offline"));
    assert_eq!(c.thread_caption(), "sample");
    assert_eq!(c.chips.list(thread_place()).len(), 2);
    c.event(Event::Key(Key::Enter), 0);
    assert!(matches!(c.take_action(), Some(Action::Files { .. })));
    c.finish_send(0, None);
    assert!(!c.chips.any(thread_place()));
    assert_eq!(c.thread_caption(), "");
    assert_eq!(c.room().draft.body, "channel");
    c.event(Event::Text("sample".into()), 0);
    click(&mut c, 36, 655);
    // The command gives the reply a time, and its send schedules it.
    find(&mut c, web!("composer.command.schedule.label"));
    confirm_time(&mut c);
    c.event(Event::Key(Key::Enter), 0);
    let (tag, op) = sent_later(&mut c);
    assert!(matches!(op,Op::Agenda(Request::Save(body,_)) if body=="sample"));
    c.chat_result(0, tagged(tag, ResultView::Error("offline")));
    assert_eq!(c.thread_caption(), "sample");
    c.drop_thread_time();
    click(&mut c, 36, 655);
    find(&mut c, web!("composer.command.code.label"));
    let draft = c.thread_draft().unwrap();
    assert_eq!((draft.is_code(), draft.body.as_str()), (true, "sample"));
    assert!(!c.room().draft.is_code());
    c.event(Event::Drop("file.png".into()), 0);
    c.thread_changed(0, ThreadChange::Removed("0".into()));
    assert!(!c.tools.is_open() && !c.panel.open);
    c.event(Event::Key(Key::Enter), 0);
    assert!(c.take_action().is_none());
    assert_eq!(c.room().draft.body, "channel");
    assert!(!c.chips.any(0));
}

#[test]
fn poll_form_and_scheduled_files_keep_root() {
    use crate::composer::chips::uploaded;
    use stellarr_client::chat_ops::agenda::{Request, View};
    let mut c = scene(680, 700);
    load(&mut c, true, 3);
    c.event(Event::Text("caption".into()), 0);
    c.run_named("poll");
    for value in ["Question", "A", "B"] {
        c.event(Event::Text(value.into()), 0);
        c.event(Event::Key(Key::Enter), 0);
    }
    // Past the new third answer, its buttons and the choices to "send".
    for _ in 0..7 {
        c.event(Event::Tab { reverse: false }, 0);
    }
    c.event(Event::Key(Key::Enter), 0);
    let Some(Action::Chat(0, Op::ThreadPost(root, op))) = c.take_action() else {
        panic!()
    };
    assert_eq!(root, "0");
    assert!(matches!(*op, Op::Poll { .. }));
    c.chat_result(0, ResultView::Done);
    assert_eq!(c.thread_caption(), "caption");
    // A file on the thread's field goes with its words when the reply is
    // sent for later, as the web schedules the composer's files.
    c.event(Event::Drop("file.png".into()), 0);
    let ids = attached(&mut c);
    c.chat_result(0, uploaded(ids[0], "f1"));
    c.run_named("schedule");
    confirm_time(&mut c);
    c.event(Event::Key(Key::Enter), 0);
    let (tag, op) = sent_later(&mut c);
    assert!(
        matches!(op,Op::Agenda(Request::Attached(files,body,_)) if files==["f1"] && body=="caption")
    );
    let saved = View::Changed("Zaplanowano", Request::AccountQueue);
    c.chat_result(0, tagged(tag, ResultView::Agenda(saved)));
    assert!(!c.chips.any(thread_place()));
    assert_eq!(c.thread_caption(), "");
    assert!(c.thread_later_at().is_none());
    assert!(!c.tools.is_open());
}

#[test]
fn rail_click_and_lost_access_never_resurrect_a_draft_or_attachment() {
    let mut scene = scene(1440, 900);
    let point = |s: &ChatScene, target| {
        let (_, rect) = s
            .controls()
            .into_iter()
            .find(|(c, _)| *c == target)
            .unwrap();
        (rect.x + 10, rect.y + 10)
    };
    scene.channel_threads(0, threads(&[("0", 1)]));
    // On the row the cog shows and the toggle stands beside it.
    let (x, y) = point(&scene, Channel(0));
    scene.event(Event::Move(x, y), 0);
    let (x, y) = point(&scene, ThreadList(0));
    click(&mut scene, x, y);
    assert!(scene.take_action().is_none());
    let (x, y) = point(&scene, ThreadRow(0, 0));
    click(&mut scene, x, y);
    let Some(Action::Lookup(0, token, Some(Op::Thread(id)))) = scene.take_action() else {
        panic!()
    };
    scene.lookup_result(0, token, ResultView::Thread(id, rows(2)));
    assert!(scene.panel.reader.as_ref().unwrap().expanded);
    scene.thread_field_focus();
    scene.event(Event::Text("secret".into()), 0);
    scene.event(Event::Drop("file.png".into()), 0);
    assert!(scene.chips.any(thread_place()));
    scene
        .timing
        .threads
        .insert((0, "0".into()), tomorrow_at_nine());
    // The file is not up yet: nothing goes.
    select(&mut scene, 0);
    assert!(scene.take_action().is_none());
    scene.shell.order = vec![1];
    scene.retain_threads();
    assert!(!scene.tools.is_open() && !scene.panel.open);
    // The words and the file wait for the channel to come back, with the
    // time.
    assert!(scene.chips.any(thread_place()));
    assert_eq!(scene.threads.drafts[&(0, "0".into())].body, "secret");
    assert_eq!(scene.timing.threads.len(), 1);
    scene.lookup_result(0, token, ResultView::Thread("0".into(), rows(2)));
    assert!(scene.panel.reader.is_none());
}

#[test]
fn thread_chips_stand_over_the_bar_and_go_with_the_reply() {
    use crate::accessibility::{Snapshot, Target};
    use crate::composer::chips::{Part, uploaded};
    crate::language::sign_in(crate::language::Locale::Pl);
    let mut c = scene(1440, 900);
    load(&mut c, false, 3);
    c.take_scheduled(waiting_rows());
    let r = c.thread_rect();
    let bare = c.thread_box(r);
    let body = c.thread_body().height;
    for name in ["a.png", "b.png", "c.png"] {
        c.event(Event::Drop(name.into()), 0);
    }
    let ids = attached(&mut c);
    assert_eq!(ids.len(), 3);
    assert!(!c.chips.any(0));
    // The strip stands over the bar of scheduled replies, as the web's
    // chips stand over its bar; the bar keeps its place on the field and
    // the transcript makes room.
    let laid = c.thread_box(r);
    assert_eq!(laid.base(), bare.base());
    let lowest = laid
        .chips
        .chips
        .iter()
        .map(|p| p.frame.y + p.frame.height as i32)
        .max()
        .unwrap();
    assert!(lowest <= laid.top() - c.thread_waiting_reserve());
    assert!(c.thread_body().height < body);
    // The chips' buttons come after Close and before Pokaż, named as the
    // channel's are, and Send says it waits for them.
    let names: Vec<(String, Option<String>)> = Snapshot::new(1., None, Some(&c))
        .items
        .iter()
        .filter(|i| matches!(i.target(), Target::Thread(_)))
        .filter_map(|i| {
            let label = i.node.label()?.to_owned();
            Some((label, i.node.description().map(str::to_owned)))
        })
        .collect();
    let at = |name: &str| names.iter().position(|(l, _)| l == name).unwrap();
    assert_eq!(at("Usuń załącznik 1"), at(web!("room.closeThread")) + 1);
    assert_eq!(at("Usuń załącznik 3"), at("Usuń załącznik 2") + 1);
    assert_eq!(at(web!("scheduled.bar.show")), at("Usuń załącznik 3") + 1);
    let about = names[at("Usuń załącznik 1")].1.clone().unwrap();
    assert!(about.starts_with("Załącznik 1"), "{about}");
    assert!(
        names
            .iter()
            .any(|(l, _)| l == web!("composer.waitForAttachments"))
    );
    // A key on a chip's remove takes it and keeps the keyboard on the
    // strip.
    c.panel.focused = true;
    c.panel.stop = Some(Hit::Chip(2, Part::Remove));
    c.event(Event::Key(Key::Enter), 0);
    assert_eq!(c.chips.list(thread_place()).len(), 2);
    assert_eq!(c.panel.stop, Some(Hit::Chip(1, Part::Remove)));
    assert!(
        c.take_uploads()
            .iter()
            .any(|(_, op)| matches!(op, Op::Detach(chip) if *chip == ids[2]))
    );
    c.chat_result(0, uploaded(ids[0], "fa"));
    c.chat_result(0, uploaded(ids[1], "fb"));
    // Carried over the other chip and let go, the first lands after it.
    let grip = |c: &ChatScene, n: usize| {
        let f = c.thread_box(c.thread_rect()).chips.chips[n].frame;
        (f.x + 20, f.y + f.height as i32 / 2)
    };
    let (x, y) = grip(&c, 0);
    c.event(Event::Move(x, y), 0);
    c.event(Event::Down, 0);
    let (x, y) = grip(&c, 1);
    c.event(Event::Move(x - 3, y), 0);
    c.event(Event::Move(x, y), 0);
    c.draw(&mut Surface::new(1440, 900));
    c.event(Event::Up, 0);
    let names: Vec<_> = c
        .chips
        .list(thread_place())
        .iter()
        .map(|chip| chip.name.clone())
        .collect();
    assert_eq!(names, ["b.png", "a.png"]);
    assert!(c.take_action().is_none());
    // Typing gives the keys back to the field, and Send takes the files in
    // their new order with the words.
    c.event(Event::Text("hej".into()), 0);
    c.event(Event::Key(Key::Enter), 0);
    assert_eq!(
        c.take_action(),
        Some(Action::Files {
            room: 0,
            reply: Some("0".into()),
            content: "hej".into(),
            files: vec!["fb".into(), "fa".into()],
        })
    );
    c.finish_send(0, None);
    assert!(!c.chips.any(thread_place()));
    assert_eq!(c.thread_box(r).chips.height, 0);
    assert_eq!(c.thread_caption(), "");
}

fn rich_rows(count: usize) -> Vec<Wire> {
    use stellarr_client::chat_ops::{Answer, Attachment, Embed, Poll, Reaction};
    let mut list = rows(count);
    for (n, m) in list.iter_mut().enumerate() {
        match n % 3 {
            0 => {
                m.poll = Some(Poll {
                    question: "Gdzie się spotykamy?".into(),
                    multiple: false,
                    voters: 3,
                    ends_at: "2030-01-01T00:00:00Z".into(),
                    ended_at: None,
                    mine: Some(vec![1]),
                    answers: vec![
                        Answer {
                            id: 1,
                            text: "Przy bramie".into(),
                            votes: 2,
                            emoji: None,
                        },
                        Answer {
                            id: 2,
                            text: "Na rynku".into(),
                            votes: 1,
                            emoji: None,
                        },
                    ],
                })
            }
            1 => {
                m.attachments.push(Attachment {
                    id: "plan".into(),
                    name: "trasa.pdf".into(),
                    size: 4096,
                    content_type: "application/pdf".into(),
                    is_voice_message: false,
                    preview_url: None,
                    ..Default::default()
                });
                m.reactions = vec![
                    Reaction {
                        emoji: stellarr_client::HEART.into(),
                        count: 2,
                        mine: true,
                    },
                    Reaction {
                        emoji: "👍".into(),
                        count: 1,
                        mine: false,
                    },
                ];
            }
            _ => {
                m.content = "https://mapy.example/noc".into();
                m.embeds.push(Embed {
                    url: m.content.clone(),
                    domain: "mapy.example".into(),
                    title: Some("Nocna wyprawa".into()),
                    description: Some("Trasa do obserwatorium".into()),
                    ..Default::default()
                });
            }
        }
    }
    list
}

/// Clicks a part of the poll the thread's first message holds, where it
/// lies now.
fn click_poll(c: &mut ChatScene, part: PollPart) {
    let r = poll_part(c, part);
    click(c, r.x + 10, r.y + 10);
}
fn poll_part(c: &ChatScene, part: PollPart) -> Rect {
    let front = c.thread_front().unwrap();
    let at = front.material(0);
    let parts = front.messages[0].poll_parts((at.x, at.y), at.width);
    let part = |(p, _): &&(PollPart, Rect)| *p == part;
    parts.iter().find(part).expect("the part is there").1
}

#[test]
fn a_polls_pick_outlives_new_replies_and_its_voters_show_under_the_pointer() {
    use stellarr_client::chat_ops::agenda::{Request, View, Voters, events::Person};
    let mut c = scene(1440, 900);
    load(&mut c, false, 1);
    c.thread_result(ResultView::Thread("0".into(), rich_rows(1)));
    // The second answer's names, asked for once.
    let r = poll_part(&c, PollPart::Answer(1));
    c.event(Event::Move(r.x + 20, r.y + 10), 0);
    let Some(Action::Chat(0, Op::Tagged(tag, op))) = c.take_action() else {
        panic!("the voters are asked for")
    };
    assert_eq!(*op, Op::Agenda(Request::Voters("0".into(), 2, None)));
    let page = Voters {
        voters: vec![Person {
            id: "ola".into(),
            display_name: "Ola".into(),
        }],
        next_cursor: None,
    };
    let page = ResultView::Agenda(View::Voters("0".into(), 2, page));
    c.chat_result(0, ResultView::Tagged(tag, Box::new(page)));
    assert!(c.take_action().is_none());
    let shot = |c: &ChatScene| {
        let mut s = Surface::new(1440, 900);
        c.draw(&mut s);
        let at = ((r.y + r.height as i32 + 8) * 1440 + r.x + 60) as usize;
        s.pixels()[at * 4..][..4].to_vec()
    };
    let shown = shot(&c);
    c.event(Event::Move(r.x - 40, r.y + 10), 0);
    assert_ne!(shown, shot(&c), "the names lie under the answer");

    // The vote is being changed when somebody answers in the thread.
    click_poll(&mut c, PollPart::Change);
    click_poll(&mut c, PollPart::Answer(1));
    let mut more = rich_rows(1);
    more.extend(rows(2).pop());
    c.thread_result(ResultView::Thread("0".into(), more));
    click_poll(&mut c, PollPart::Vote);
    assert!(matches!(
        c.take_action(),
        Some(Action::Chat(0, Op::Tagged(_, op))) if *op == Op::Vote("0".into(), vec![2])
    ));
}

#[test]
fn detached_targets_follow_painted_geometry_and_current_permissions() {
    for w in [320, 680, 1440] {
        let mut c = scene(w, 900);
        load(&mut c, false, 3);
        c.thread_result(ResultView::Thread("0".into(), rich_rows(3)));
        let front = c.thread_front().unwrap();
        let (file, card) = (front.material(1), front.material(2));
        let [face, _] = front.author(1).unwrap();
        let chips = front.chips(1);
        assert!(c.room().messages.is_empty());
        click_poll(&mut c, PollPart::Change);
        click_poll(&mut c, PollPart::Answer(1));
        click_poll(&mut c, PollPart::Vote);
        let Some(Action::Chat(0, Op::Tagged(tag, op))) = c.take_action() else {
            panic!("the vote goes out")
        };
        assert_eq!(*op, Op::Vote("0".into(), vec![2]));
        c.chat_result(0, ResultView::Tagged(tag, Box::new(ResultView::Done)));
        click(&mut c, chips[0].x + 5, chips[0].y + 4);
        assert!(matches!(c.take_action(),Some(Action::Chat(0,Op::React(id,_,false))) if id=="1"));
        c.chat_result(0, ResultView::Done);
        click(
            &mut c,
            file.x + file.width.min(420) as i32 - 24,
            file.y + 38,
        );
        assert!(
            matches!(c.take_action(),Some(Action::Chat(0,Op::Download(id,f))) if id=="1"&&f=="plan")
        );
        c.chat_result(0, ResultView::Done);
        click(&mut c, card.x + 12, card.y + 16);
        assert!(!c.tools.is_open());
        assert!(matches!(c.take_action(), Some(Action::OpenWeb(_))));
        click(&mut c, face.x + 9, face.y + 9);
        assert!(
            matches!(c.take_action(),Some(Action::Social(stellarr_client::social::Op::Profile(id,_))) if id.ends_with("02"))
        );
        c.event(Event::Key(Key::Escape), 0);
        // A chip is a toggle whoever reads it, as the web's: the server
        // decides who may react.
        c.composer_permissions(vec!["viewChannel".into()]);
        click(&mut c, chips[1].x + 5, chips[1].y + 4);
        assert!(
            matches!(c.take_action(),Some(Action::Chat(0,Op::React(id,e,true))) if id=="1" && e=="👍")
        );
        assert!(!c.tools.is_open());
    }
}

#[test]
fn changes_cancel_row_clicks_and_stale_dialogs() {
    let mut c = scene(680, 900);
    load(&mut c, true, 3);
    c.thread_result(ResultView::Thread("0".into(), rich_rows(3)));
    let front = c.thread_front().unwrap();
    let (chip, dots) = (front.chips(1)[0], front.dots(1));
    c.event(Event::Move(chip.x + 2, chip.y + 6), 0);
    c.event(Event::Down, 0);
    c.thread_result(ResultView::Thread("0".into(), rich_rows(3)));
    c.event(Event::Up, 0);
    assert!(c.take_action().is_none());
    // The phone's dots raise the message's actions.
    click(&mut c, dots.x + 20, dots.y + 16);
    assert!(c.action_sheet_nodes().is_some());
    c.thread_changed(0, ThreadChange::Removed("1".into()));
    assert!(c.action_sheet_nodes().is_none());
    select(&mut c, 0);
    assert!(c.take_action().is_none() && !c.tools.is_open());
    c.thread_changed(0, ThreadChange::Removed("0".into()));
    assert!(!c.panel.reading());
}

#[test]
fn spoiler_and_link_share_text_layout_across_refresh() {
    let mut c = scene(320, 700);
    load(&mut c, true, 1);
    let mut list = rows(1);
    list[0].content = "||https://mapy.example/noc||".into();
    c.thread_result(ResultView::Thread("0".into(), list.clone()));
    let (x, y) = c.thread_front().unwrap().words(0);
    let (x, y) = (x + 4, y + 7);
    click(&mut c, x, y);
    assert!(!c.tools.is_open());
    c.thread_result(ResultView::Thread("0".into(), list.clone()));
    click(&mut c, x, y);
    let opened = Action::OpenWeb("https://mapy.example/noc".into());
    assert_eq!(c.take_action(), Some(opened));
    list[0].content = "||https://mapy.example/new||".into();
    c.thread_result(ResultView::Thread("0".into(), list));
    click(&mut c, x, y);
    assert!(c.take_action().is_none());
}

#[test]
fn keyboard_menu_and_multi_vote_stay_on_the_selected_reply() {
    let mut c = scene(320, 700);
    load(&mut c, true, 50);
    let mut data = rich_rows(50);
    data[48].poll.as_mut().unwrap().multiple = true;
    c.thread_result(ResultView::Thread("0".into(), data));
    for key in [Key::Up, Key::Up, Key::Enter, Key::Down, Key::Enter] {
        c.event(Event::Key(key), 0);
    }
    assert!(
        matches!(c.take_action(),Some(Action::Chat(0,Op::Vote(id,v))) if id=="48" && v==vec![1,2])
    );
    c.chat_result(0, ResultView::Done);
    c.event(Event::Key(Key::Escape), 0);
    assert!(c.panel.reading());
    assert!(c.panel.reader.as_ref().unwrap().selected.is_none());
}

#[test]
fn only_open_thread_metadata_invalidates_and_deletion_closes_detached_image() {
    let mut c = scene(680, 900);
    load(&mut c, true, 2);
    let mut data = rich_rows(2);
    data[1].attachments[0].content_type = "image/png".into();
    data[1].attachments[0].width = Some(640);
    data[1].attachments[0].height = Some(480);
    c.thread_result(ResultView::Thread("0".into(), data));
    c.thread_metadata(1, "1");
    c.thread_metadata(0, "other");
    assert!(!c.panel.reader.as_ref().unwrap().dirty);
    for _ in 0..10 {
        c.thread_metadata(0, "1")
    }
    assert!(c.panel.reader.as_ref().unwrap().dirty && c.threads.stale.is_empty());
    let a = c.thread_front().unwrap().material(1);
    click(&mut c, a.x + 5, a.y + 20);
    assert!(c.gallery_open() && matches!(c.take_action(), Some(Action::Photo(_))));
    c.thread_changed(0, ThreadChange::Removed("1".into()));
    assert!(!c.gallery_open());
    c.close_channel_panel();
    c.thread_metadata(0, "1");
    assert!(c.threads.stale.is_empty())
}

#[test]
fn response_controls_match_in_channel_and_thread() {
    let mut c = scene(320, 700);
    let posts = rich_rows(2).into_iter().map(Arc::new).collect::<Vec<_>>();
    c.snapshot(
        0,
        posts.iter().map(|m| Message {
            raw: Some(m),
            id: &m.id,
            name: &m.author.display_name,
            author_id: &m.author.id,
            created_at: &m.created_at,
            own: m.id == "0",
            edited: false,
            likes: 0,
            liked: false,
            reply: None,
            content: &m.content,
        }),
        false,
    );
    let g = &c.geometry;
    let x = g.viewport.x + g.padding() + 52;
    let w = g.column().min(420);
    let file = c.material(1).y;
    for part in [PollPart::Change, PollPart::Answer(1), PollPart::Vote] {
        let parts = c.poll_controls(0).into_iter();
        let (_, r) = { parts }
            .find(|(c, _)| *c == Control::Poll(0, part))
            .unwrap();
        click(&mut c, r.x + 10, r.y + 10);
    }
    assert!(matches!(
        c.take_action(),
        Some(Action::Chat(0, Op::Tagged(_, op))) if *op == Op::Vote("0".into(), vec![2])
    ));
    click(&mut c, x + w as i32 - 24, file + 38);
    assert!(
        matches!(c.take_action(),Some(Action::Chat(0,Op::Download(id,f))) if id=="1"&&f=="plan")
    );
}

#[test]
fn thread_voice_playback_and_ended_poll_are_scoped() {
    let mut c = scene(680, 900);
    load(&mut c, true, 2);
    let mut list = rich_rows(2);
    list[0].poll.as_mut().unwrap().ended_at = Some("2026-12-19".into());
    let file = &mut list[1].attachments[0];
    file.is_voice_message = true;
    file.content_type = "audio/ogg".into();
    c.thread_result(ResultView::Thread("0".into(), list));
    let front = c.thread_front().unwrap();
    let (poll, audio) = (front.material(0), front.material(1));
    // Nothing is left to press on a poll that is over.
    let row = &c.panel.reader.as_ref().unwrap().rows[0];
    let parts = row.poll_parts((poll.x, poll.y), poll.width);
    assert!(parts.iter().all(|(p, _)| matches!(p, PollPart::Answer(_))));
    click(&mut c, poll.x + 16, poll.y + 75);
    // The pointer over an answer asks who gave it, and the press asks nothing.
    use stellarr_client::chat_ops::agenda::Request;
    let asked = c.take_action();
    assert!(
        matches!(&asked, Some(Action::Chat(0, Op::Tagged(_, op)))
            if matches!(&**op, Op::Agenda(Request::Voters(id, ..)) if id == "0")),
        "{asked:?}"
    );
    assert!(!c.tools.is_open() && c.take_action().is_none());
    // The voice note's own play button asks for the file.
    click(&mut c, audio.x + 16, audio.y + 25);
    assert!(matches!(c.take_action(),Some(Action::Chat(0,Op::Play(id,f))) if id=="1"&&f=="plan"));
}

#[test]
fn poll_end_requires_the_author_and_confirmation() {
    let mut c = scene(320, 700);
    load(&mut c, true, 1);
    let mut list = rich_rows(1);
    c.thread_result(ResultView::Thread("0".into(), list.clone()));
    let a = c.thread_front().unwrap().material(0);
    click_poll(&mut c, PollPart::End);
    let [no, _] = c.ask_answers().unwrap();
    assert!(c.take_action().is_none());
    click(&mut c, no.x + 9, no.y + 9);
    assert!(!c.tools.is_open() && c.take_action().is_none());
    click_poll(&mut c, PollPart::End);
    // A reader hears the question alone, and moves to its "yes".
    let tree = crate::accessibility::Snapshot::new(1., None, Some(&c));
    assert_eq!(tree.items[0].node.role(), accesskit::Role::Dialog);
    assert_eq!(tree.items.iter().filter(|i| i.focused).count(), 1);
    let end = tree.items.iter().find(|i| {
        i.node.role() == accesskit::Role::Button && i.node.label() == Some(web!("poll.end"))
    });
    assert!(end.unwrap().focus(None, Some(&mut c)));
    c.event(Event::Key(Key::Enter), 0);
    assert!(matches!(c.take_action(),Some(Action::Chat(0,Op::End(id))) if id=="0"));
    c.chat_result(0, ResultView::Done);
    list[0].author.id = "viewer".into();
    c.thread_result(ResultView::Thread("0".into(), list));
    let row = &c.panel.reader.as_ref().unwrap().rows[0];
    let parts = row.poll_parts((a.x, a.y), a.width);
    assert!(parts.iter().all(|(p, _)| *p != PollPart::End));
}

#[test]
fn the_heads_buttons_spread_and_close_the_thread_where_the_web_has_them() {
    // From 1280 px beside the room, below that over it.
    for w in [1440, 1100, 420] {
        let mut c = scene(w, 900);
        load(&mut c, false, 3);
        let r = c.thread_rect();
        let right = r.x + r.width as i32;
        for (coarse, side, y) in [(false, 32, 10), (true, 44, 4)] {
            c.pointer_coarse(coarse);
            let [(_, spread), (_, close)] = c.thread_head_buttons(r);
            assert_eq!(
                close,
                Rect::new(right - 10 - side, y, side as u32, side as u32)
            );
            assert_eq!(spread.x, close.x - 2 - side);
        }
        c.pointer_coarse(false);
        let press = |c: &mut ChatScene, n: usize| {
            let b = c.thread_head_buttons(c.thread_rect())[n].1;
            for e in [Event::Move(b.x + 1, b.y + 31), Event::Down, Event::Up] {
                c.event(e, 0);
            }
        };
        press(&mut c, 0);
        assert_eq!(c.panel_rect().width, c.geometry.view.width, "{w}");
        press(&mut c, 1);
        assert!(!c.panel.open, "{w}");
    }
}
#[test]
fn tab_walks_the_reader_in_the_web_order_and_keys_press_its_buttons() {
    use crate::accessibility::{Snapshot, Target};
    let names = |c: &ChatScene| -> Vec<String> {
        Snapshot::new(1., None, Some(c))
            .items
            .iter()
            .filter(|i| matches!(i.target(), Target::Thread(_)))
            .filter_map(|i| i.node.label().map(str::to_owned))
            .collect()
    };
    let mut c = scene(1440, 900);
    load(&mut c, false, 3);
    // Tab from the page enters the reader at its first button.
    c.panel.focused = false;
    assert!(c.tab_into_panel(false));
    assert_eq!(c.panel.stop, Some(Hit::Expand));
    c.panel.stop = None;
    assert_eq!(
        names(&c)[..4],
        [
            web!("room.expandThread"),
            web!("room.closeThread"),
            web!("composer.commands.open"),
            web!("room.threadPlaceholder"),
        ]
    );
    // From the field, Tab goes to the field's buttons; Shift+Tab back to
    // the plus.
    c.event(Event::Tab { reverse: false }, 0);
    assert_eq!(c.panel.stop, Some(Hit::Format));
    c.event(Event::Tab { reverse: true }, 0);
    assert_eq!(c.panel.stop, None);
    c.event(Event::Tab { reverse: true }, 0);
    assert_eq!(c.panel.stop, Some(Hit::Extras));
    c.event(Event::Tab { reverse: true }, 0);
    let last = Control::Reply(2);
    assert_eq!(c.panel.stop, Some(Hit::Entry(last)));
    tab_to(&mut c, true, Hit::Expand);
    c.event(Event::Key(Key::Enter), 0);
    assert!(c.panel_rect().width > PANEL_WIDTH);
    assert_eq!(names(&c)[0], web!("room.restoreThread"));
    // Typing goes back to the field.
    c.event(Event::Text("a".into()), 0);
    assert_eq!(c.panel.stop, None);
    assert_eq!(c.thread_caption(), "a");
    // Space presses Close as a click would.
    tab_to(&mut c, true, Hit::Close);
    c.event(Event::Text(" ".into()), 0);
    assert!(!c.panel.reading());
}

#[test]
fn tab_leaves_a_thread_beside_the_room_and_a_reader_has_both() {
    use crate::accessibility::{Snapshot, Target};
    let mut c = scene(1440, 900);
    load(&mut c, false, 3);
    c.panel.stop = Some(Hit::Expand);
    c.event(Event::Tab { reverse: true }, 0);
    assert!(c.panel.reading() && !c.panel.focused);
    let page = Target::Shell(c.focus.focused.expect("a control of the page"));
    let tree = Snapshot::new(1., None, Some(&c));
    let lit: Vec<_> = tree.items.iter().filter(|i| i.focused).collect();
    assert!(lit.len() == 1 && *lit[0].target() == page);
    assert!(
        tree.items
            .iter()
            .any(|i| matches!(i.target(), Target::Thread(_)))
    );
    // On from there, the thread is next.
    c.event(Event::Tab { reverse: false }, 0);
    assert!(c.panel.focused && c.panel.stop == Some(Hit::Expand));
}

#[test]
fn tab_leaves_a_thread_over_the_room_for_what_stands_beside_it() {
    use crate::accessibility::{Snapshot, Target, parts::Part};
    let room = |c: &ChatScene| {
        let tree = Snapshot::new(1., None, Some(c));
        let mut shell = tree.items.iter().filter_map(|i| match i.target() {
            Target::Shell(k) => Some(*k),
            _ => None,
        });
        shell.any(|k| Part::of(k, true) == Part::Room)
    };
    // Spread over the room: the rail and the people are left.
    let mut c = scene(1440, 900);
    load(&mut c, false, 3);
    assert!(room(&c));
    c.panel.stop = Some(Hit::Expand);
    c.event(Event::Key(Key::Enter), 0);
    assert!(!room(&c));
    let tree = Snapshot::new(1., None, Some(&c));
    let spread = tree.items.iter().find(|i| i.focused).unwrap();
    assert_eq!(spread.node.toggled(), Some(accesskit::Toggled::True));
    c.event(Event::Tab { reverse: true }, 0);
    assert!(c.panel.reading() && !c.panel.focused);
    let last = c.focus.focused.expect("a control beside the thread");
    assert!(Part::of(last, true) != Part::Room);
    c.event(Event::Tab { reverse: false }, 0);
    assert!(c.panel.focused && c.panel.stop == Some(Hit::Expand));
    // On a phone it is all there is, so Tab goes round in it.
    let mut c = scene(420, 900);
    load(&mut c, false, 3);
    assert!(!room(&c));
    c.panel.stop = Some(Hit::Expand);
    c.event(Event::Tab { reverse: true }, 0);
    assert!(c.panel.focused && c.panel.stop != Some(Hit::Expand));
    c.event(Event::Tab { reverse: false }, 0);
    assert_eq!(c.panel.stop, Some(Hit::Expand));
}

#[test]
fn links_and_covered_spoilers_in_a_thread_take_the_keyboard() {
    use crate::accessibility::{Snapshot, Target};
    use crate::inline::stops::Stop;
    let words = |c: &ChatScene| -> Vec<(String, bool)> {
        Snapshot::new(1., None, Some(c))
            .items
            .iter()
            .filter(|i| matches!(i.target(), Target::ThreadEntry(Control::Words(..))))
            .map(|i| {
                let name = i.node.label().or(i.node.value()).unwrap();
                (name.to_owned(), i.focused)
            })
            .collect()
    };
    let shown = |c: &mut ChatScene, list: &[Wire]| {
        c.thread_result(ResultView::Thread("0".into(), list.to_vec()))
    };
    let mut c = scene(1440, 900);
    load(&mut c, false, 3);
    let mut list = rows(3);
    list[1].content = "[mapa](https://mapy.example/noc) i ||to tu||".into();
    shown(&mut c, &list);
    c.panel.focused = false;
    assert!(c.tab_into_panel(false));
    // The messages lead to the field's plus.
    let tab = |c: &mut ChatScene| {
        c.event(Event::Tab { reverse: false }, 0);
        while !matches!(
            c.panel.stop,
            None | Some(Hit::Entry(Control::Words(..)) | Hit::Extras)
        ) {
            c.event(Event::Tab { reverse: false }, 0);
        }
        c.panel.stop
    };
    let (link, spoiler) = (Stop::Link(0), Stop::Spoiler(0));
    let on = |i, stop| Some(Hit::Entry(Control::Words(i, stop)));
    assert_eq!(tab(&mut c), on(1, link));
    // A link takes Enter alone.
    c.take_action();
    c.event(Event::Text(" ".into()), 0);
    assert!(c.take_action().is_none());
    c.event(Event::Key(Key::Enter), 0);
    let map = Action::OpenWeb("https://mapy.example/noc".into());
    assert_eq!(c.take_action(), Some(map));
    assert_eq!(tab(&mut c), on(1, spoiler));
    let label = web!("message.spoiler").to_owned();
    assert_eq!(words(&c), [("mapa".to_owned(), false), (label, true)]);
    // Uncovered, it keeps the keyboard while it is read, also when a reply
    // comes in before it.
    c.event(Event::Text(" ".into()), 0);
    let hidden = ("to tu".to_owned(), true);
    assert_eq!(words(&c)[1], hidden);
    let mut earlier = rows(1).remove(0);
    earlier.id = "z".into();
    list.insert(1, earlier);
    shown(&mut c, &list);
    assert_eq!(c.panel.stop, on(2, spoiler));
    assert_eq!(words(&c)[1], hidden);
    c.thread_changed(0, ThreadChange::Removed("z".into()));
    assert_eq!(c.panel.stop, on(1, spoiler));
    assert_eq!(tab(&mut c), Some(Hit::Extras));
    // A reader's own focus goes to the link and nowhere it is not.
    let at = |c: &ChatScene, stop| {
        let mut items = Snapshot::new(1., None, Some(c)).items.into_iter();
        items.find(|i| *i.target() == Target::ThreadEntry(Control::Words(1, stop)))
    };
    assert!(at(&c, spoiler).is_none());
    assert!(at(&c, link).unwrap().focus(None, Some(&mut c)));
    assert_eq!(c.panel.stop, on(1, link));
}

#[test]
fn a_threads_formatting_bar_takes_the_keyboard_and_is_read() {
    use crate::accessibility::Snapshot;
    let mut c = scene(1440, 900);
    load(&mut c, false, 1);
    let open = |c: &mut ChatScene| {
        tab_to(c, false, Hit::Format);
        c.event(Event::Key(Key::Enter), 0);
    };
    let focused = |c: &ChatScene| {
        let tree = Snapshot::new(1., None, Some(c));
        let mut lit = tree.items.into_iter().filter(|i| i.focused);
        lit.next().and_then(|i| i.node.label().map(str::to_owned))
    };
    c.event(Event::Text("noc".into()), 0);
    c.event(Event::Key(Key::SelectAll), 0);
    open(&mut c);
    tab_to(&mut c, false, Hit::Style(Key::Bold));
    assert_eq!(focused(&c).as_deref(), Some(web!("composer.formatBold")));
    // Escape closes the bar and leaves the keyboard on its button.
    c.event(Event::Key(Key::Escape), 0);
    assert_eq!(c.panel.stop, Some(Hit::Format));
    c.event(Event::Key(Key::Enter), 0);
    tab_to(&mut c, false, Hit::Style(Key::Bold));
    c.event(Event::Key(Key::Enter), 0);
    // The words are marked and the field has the keyboard again.
    assert_eq!(c.threads.drafts[&(0, "0".into())].body, "**noc**");
    assert_eq!(c.panel.stop, None);
    let field = web!("room.threadPlaceholder");
    assert_eq!(focused(&c).as_deref(), Some(field));
}

/// The thread's first three messages with everything a message can carry: a
/// poll, a file and reactions, a link's card and a voice note.
fn laden(w: u32, h: u32) -> ChatScene {
    let mut c = scene(w, h);
    load(&mut c, false, 3);
    let mut list = rich_rows(3);
    let mut note = list[1].attachments[0].clone();
    note.id = "note".into();
    note.is_voice_message = true;
    note.content_type = "audio/ogg".into();
    note.duration_seconds = Some(stellarr_client::chat_ops::Seconds(12.));
    list[2].attachments.push(note);
    c.thread_result(ResultView::Thread("0".into(), list));
    c
}

#[test]
fn what_a_threads_messages_have_to_press_is_reached_read_and_pressed() {
    use crate::accessibility::{Snapshot, Target};
    use crate::chat_ops::ClipPart;
    use crate::transcript::HeadStop;
    use Control::*;
    let mut c = laden(1440, 900);
    c.panel.focused = false;
    assert!(c.tab_into_panel(false));
    let mut walked = vec![];
    while c.panel.stop != Some(Hit::Extras) {
        if let Some(Hit::Entry(c)) = c.panel.stop {
            walked.push(c);
        }
        c.event(Event::Tab { reverse: false }, 0);
    }
    let tree = Snapshot::new(1., None, Some(&c));
    let read = |i: &crate::accessibility::Item| match i.target() {
        Target::ThreadEntry(c) => Some(*c),
        _ => None,
    };
    let told: Vec<_> = tree.items.iter().filter_map(read).collect();
    assert_eq!(told.len(), walked.len());
    assert!(walked.iter().all(|c| told.contains(c)), "{walked:?}");
    let some = |want: fn(&Control) -> bool| walked.iter().copied().find(want).unwrap();
    let name = some(|c| matches!(c, Head(1, HeadStop::Name)));
    let card = some(|c| matches!(c, Preview(2, _)));
    let play = some(|c| matches!(c, Clip(2, _, ClipPart::Play)));
    let change = some(|c| matches!(c, Poll(0, PollPart::Change)));
    // A reader's press puts the keyboard there and gives it Enter.
    let press = |c: &mut ChatScene, on: Control| {
        let tree = Snapshot::new(1., None, Some(c));
        let mut items = tree.items.iter();
        let item = items.find(|i| *i.target() == Target::ThreadEntry(on));
        assert!(item.unwrap().focus(None, Some(c)), "{on:?}");
        c.event(Event::Key(Key::Enter), 0);
        c.take_action()
    };
    let asked = press(&mut c, Fetch(1, 0));
    assert!(matches!(asked, Some(Action::Chat(0, Op::Download(_, f))) if f == "plan"));
    let asked = press(&mut c, ReactionChip(1, 1));
    assert!(matches!(asked, Some(Action::Chat(0, Op::React(id, _, true))) if id == "1"));
    let asked = press(&mut c, play);
    assert!(matches!(asked, Some(Action::Chat(0, Op::Play(_, f))) if f == "note"));
    assert!(matches!(press(&mut c, card), Some(Action::OpenWeb(_))));
    c.event(Event::Text(" ".into()), 0);
    assert!(c.take_action().is_none(), "a link takes Enter alone");
    assert!(matches!(press(&mut c, name), Some(Action::Social(_))));
    assert!(c.shell.card.is_some());
    c.event(Event::Key(Key::Escape), 0);
    assert_eq!(c.panel.stop, Some(Hit::Entry(name)));
    // The button that went with its press leaves the keyboard at its
    // message.
    assert_eq!(press(&mut c, change), None);
    c.event(Event::Tab { reverse: false }, 0);
    let Some(Hit::Entry(on)) = c.panel.stop else {
        panic!("still in the messages")
    };
    assert_eq!(row_control(on), Some(0));
    press(&mut c, Reply(1));
    assert!(c.panel.focused && c.panel.stop.is_none(), "in the field");
}

#[test]
fn the_ring_shows_what_the_keyboard_is_on_in_a_threads_messages() {
    let mut c = laden(1440, 900);
    // Tab was used last, so the focus is visible.
    c.event(Event::Tab { reverse: false }, 0);
    let stops = c.thread_row_stops();
    let shots: Vec<_> = stops
        .iter()
        .map(|&(stop, _)| {
            c.panel.stop = Some(Hit::Entry(stop));
            let mut s = Surface::new(1440, 900);
            c.draw(&mut s);
            s
        })
        .collect();
    let around = |s: &Surface, r: Rect| -> Vec<u8> {
        let across = 4 * (r.width as usize + 8);
        (r.y - 4..r.y + r.height as i32 + 4)
            .flat_map(|y| {
                let from = 4 * (y * 1440 + r.x - 4) as usize;
                s.pixels()[from..from + across].to_vec()
            })
            .collect()
    };
    let head = |c: Control| matches!(c, Control::Head(..));
    for (&(stop, r), shot) in stops.iter().zip(&shots) {
        // Another stop of the same message, whose wash is the same.
        let other = stops.iter().position(|&(o, _)| {
            o != stop && row_control(o) == row_control(stop) && head(o) == head(stop)
        });
        let bare = &shots[other.expect("a second stop")];
        assert_ne!(around(shot, r), around(bare, r), "{stop:?}");
    }
}

#[test]
fn a_webhooks_name_in_a_thread_opens_its_card() {
    use crate::transcript::HeadStop;
    use stellarr_client::chat_ops::integration::{Integration, Marker};
    let mut c = scene(1440, 900);
    load(&mut c, false, 2);
    let mut list = rows(2);
    list[1].integration = Some(Marker {
        kind: Integration::Webhook,
        invoker: None,
        command: None,
    });
    c.thread_result(ResultView::Thread("0".into(), list));
    let name = Control::Head(1, HeadStop::Name);
    let mut stops = c.thread_row_stops().into_iter();
    let (_, r) = stops.find(|&(stop, _)| stop == name).unwrap();
    click(&mut c, r.x + 2, r.y + 2);
    let asked = c.take_action();
    assert!(matches!(asked, Some(Action::Chat(0, Op::Integration(id))) if id == "1"));
    assert!(c.shell.card.is_some());
}

#[test]
fn tab_goes_from_a_threads_editor_to_its_buttons_and_back() {
    use crate::accessibility::{Snapshot, Target};
    let mut c = scene(1440, 900);
    load(&mut c, false, 4);
    c.open_thread_edit("3");
    let lit = |c: &ChatScene, on: Control| {
        let tree = Snapshot::new(1., None, Some(c));
        let mut lit = tree.items.iter().filter(|i| i.focused);
        let there = lit.next().map(|i| i.target()) == Some(&Target::ThreadEntry(on));
        there && lit.next().is_none()
    };
    assert!(lit(&c, Control::EditField(3)));
    // Two presses on its first word take that.
    let field = c.thread_edit_keys().unwrap().0;
    c.event(Event::Move(field.x + 4, field.y + 12), 0);
    for _ in 0..2 {
        c.event(Event::Down, 0);
        c.event(Event::Up, 0);
    }
    let words = &c.thread_edit_keys().unwrap().1.draft;
    assert_eq!(&words.body[words.selection()], "Kto");
    c.event(Event::Key(Key::End), 0);
    c.event(Event::Tab { reverse: false }, 0);
    assert!(lit(&c, Control::EditCancel(3)));
    c.event(Event::Tab { reverse: true }, 0);
    c.event(Event::Text("!".into()), 0);
    let edit = |c: &ChatScene| {
        let row = c.panel.thread_row(3).unwrap();
        row.edit.as_ref().map(|e| e.draft.body.clone())
    };
    assert_eq!(edit(&c).unwrap(), "Kto idzie dziś na nocny spacer?!");
    c.event(Event::Tab { reverse: false }, 0);
    c.event(Event::Key(Key::Enter), 0);
    assert!(edit(&c).is_none() && c.panel.reading());
    assert!(!c.typing(), "the keyboard goes with the editor");
}

/// One of the author's messages for later on the first channel: a reply to
/// thread `root`, or the channel's own without one, going out `days` ahead.
fn later(id: &str, root: Option<&str>, days: i64) -> stellarr_client::chat_ops::agenda::Scheduled {
    use stellarr_client::chat_ops::agenda::{Destination, Scheduled, clock::Timestamp};
    let now = Timestamp::now().as_millisecond();
    Scheduled {
        reply_to_message_id: root.map(Into::into),
        attachments: vec![],
        failure: None,
        id: id.into(),
        content: Some(format!("Słowa {id}")),
        send_at: Timestamp::from_millisecond(now + days * 86_400_000)
            .unwrap()
            .to_string(),
        state: if days < 0 { "failed" } else { "pending" }.into(),
        target: Destination {
            kind: "channel".into(),
            channel_name: Some("ogólny".into()),
            server_name: None,
            conversation_id: None,
            channel_id: Some("00000000-0000-4000-9000-000000000000".into()),
            server_id: None,
            elsewhere: false,
            channel_index: Some(0),
        },
    }
}
/// Two replies waiting in thread "0", one there that did not go out, one
/// for the channel itself and one for another thread.
fn waiting_rows() -> Vec<stellarr_client::chat_ops::agenda::Scheduled> {
    vec![
        later("b", Some("0"), 3),
        later("c", None, 1),
        later("a", Some("0"), 1),
        later("o", Some("9"), 1),
        later("f", Some("0"), -1),
    ]
}

#[test]
fn the_thread_field_counts_its_scheduled_replies() {
    crate::language::sign_in(crate::language::Locale::Pl);
    for (w, h, expanded) in [(1280, 800, false), (420, 760, true)] {
        let mut c = scene(w, h);
        load(&mut c, expanded, 3);
        let body = c.thread_body();
        let field = c.thread_box(c.thread_rect()).frame;
        // Only the channel's own message waits: the thread has no bar.
        c.take_scheduled(vec![later("c", None, 1)]);
        assert_eq!(c.thread_waiting(), None);
        assert!(c.thread_waiting_show(field).is_none());
        assert_eq!(c.thread_body(), body);
        c.take_scheduled(waiting_rows());
        // Pending replies to this thread only, as the web's thread place.
        assert_eq!(c.thread_waiting().map(|w| w.count), Some(2));
        let (count, rest) = c.thread_waiting_words().unwrap();
        assert_eq!(count, "2 zaplanowane");
        assert!(rest.starts_with("w tym wątku, jutro o "), "{rest}");
        // The replies make room for the bar; the field stays.
        assert_eq!(c.thread_body().height, body.height - 35);
        assert_eq!(c.thread_box(c.thread_rect()).frame, field);
        // The thread's field stands in for the channel's, which counts
        // nothing meanwhile, as on the web.
        assert_eq!(c.waiting_here(), None);
        let show = c.thread_waiting_show(field).expect("Pokaż");
        // The web's bar: inset 14 px on the box, its last pixel over the
        // box's border, under the replies.
        let bar = Rect::new(field.x + 14, field.y - 35, field.width - 28, 36);
        let replies = c.thread_body();
        assert!(bar.contains(show.x, show.y) && bar.contains(show.x, show.y + 29));
        assert!(replies.y + replies.height as i32 <= bar.y - 8);
        let mut surface = Surface::new(w, h);
        c.draw(&mut surface);
        // Pokaż opens the thread's list: its replies, the failed one last.
        click(&mut c, show.x + 4, show.y + 4);
        assert!(c.tools.is_open());
        assert!(c.take_action().is_none());
        let (_, ids) = c.scheduled_list().unwrap();
        assert_eq!(ids, ["a", "b", "f"]);
        c.draw(&mut surface);
        // Escape closes the list over the thread, which stays.
        c.event(Event::Key(Key::Escape), 0);
        assert!(!c.tools.is_open());
        assert!(c.panel.reading());
        // Sent elsewhere: the bar goes and the replies take the room back.
        c.hear_scheduled(stellarr_client::live::Queued::Removed("a".into()));
        assert_eq!(c.thread_waiting().map(|w| w.count), Some(1));
        c.take_scheduled(vec![]);
        assert_eq!(c.thread_body(), body);
    }
}

#[test]
fn pokaz_over_the_thread_field_is_a_tab_stop_with_the_bars_words() {
    use crate::accessibility::{Snapshot, Target};
    crate::language::sign_in(crate::language::Locale::Pl);
    let mut c = scene(1440, 900);
    load(&mut c, false, 3);
    let named = |c: &ChatScene| -> Vec<(String, Option<String>)> {
        Snapshot::new(1., None, Some(c))
            .items
            .iter()
            .filter(|i| matches!(i.target(), Target::Thread(_)))
            .filter_map(|i| {
                let label = i.node.label()?.to_owned();
                Some((label, i.node.description().map(str::to_owned)))
            })
            .collect()
    };
    // Nothing waits: the messages lead to the plus.
    c.panel.focused = false;
    assert!(c.tab_into_panel(false));
    tab_to(&mut c, false, Hit::Extras);
    assert!(
        named(&c)
            .iter()
            .all(|(l, _)| l != web!("scheduled.bar.show"))
    );
    // With replies waiting, Pokaż stands between Close and the plus, named
    // as the web names it and read with the bar's words.
    c.take_scheduled(waiting_rows());
    let names = named(&c);
    let at = |name: &str| names.iter().position(|(l, _)| l == name).unwrap();
    assert_eq!(
        at(web!("scheduled.bar.show")),
        at(web!("room.closeThread")) + 1
    );
    assert_eq!(
        at(web!("composer.commands.open")),
        at(web!("scheduled.bar.show")) + 1
    );
    let about = names[at(web!("scheduled.bar.show"))].1.clone().unwrap();
    assert!(about.starts_with("2 zaplanowane w tym wątku"), "{about}");
    c.event(Event::Tab { reverse: true }, 0);
    assert_eq!(c.panel.stop, Some(Hit::ShowScheduled));
    let focused = Snapshot::new(1., None, Some(&c))
        .items
        .into_iter()
        .find(|i| i.node.label() == Some(web!("scheduled.bar.show")))
        .unwrap();
    assert!(focused.focused);
    // Enter presses it as a click does: the thread's list opens.
    c.event(Event::Key(Key::Enter), 0);
    let ids: Vec<String> = c
        .scheduled_list()
        .unwrap()
        .1
        .into_iter()
        .map(String::from)
        .collect();
    assert_eq!(ids, ["a", "b", "f"]);
    c.event(Event::Key(Key::Escape), 0);
    assert!(c.panel.reading());
    // Once nothing waits the bar goes, and Enter goes back to the field
    // rather than to a button that is not there.
    c.panel.focused = true;
    c.panel.stop = Some(Hit::ShowScheduled);
    c.take_scheduled(vec![]);
    c.event(Event::Key(Key::Enter), 0);
    assert_eq!(c.panel.stop, None);
    assert!(c.scheduled_list().is_none());
}

#[test]
#[ignore = "writes thread bar previews to STELLARR_PREVIEW_DIR"]
fn preview_thread_bar() {
    crate::language::sign_in(crate::language::Locale::Pl);
    for (w, h, expanded) in [(1280, 800, false), (420, 760, true)] {
        let mut c = scene(w, h);
        load(&mut c, expanded, 3);
        c.take_scheduled(waiting_rows());
        let mut surface = Surface::new(w, h);
        c.draw(&mut surface);
        crate::room_header::preview(&surface, &format!("thread-bar-{w}"));
        c.open_thread_scheduled();
        let mut surface = Surface::new(w, h);
        c.draw(&mut surface);
        crate::room_header::preview(&surface, &format!("thread-bar-list-{w}"));
    }
}

#[test]
#[ignore = "writes thread chip previews to STELLARR_PREVIEW_DIR"]
fn preview_chips_in_a_thread() {
    use crate::composer::chips::uploaded;
    use stellarr_client::chat_ops::uploads::Refusal;
    crate::language::sign_in(crate::language::Locale::Pl);
    for (w, h, expanded) in [(1280, 800, false), (420, 760, true)] {
        let mut c = scene(w, h);
        load(&mut c, expanded, 3);
        c.take_scheduled(waiting_rows());
        c.event(Event::Text("Zdjęcia z wczoraj".into()), 0);
        for name in ["brama-o-zmroku.jpg", "trasa.gpx", "spacer.png"] {
            c.event(Event::Drop(name.into()), 0);
        }
        let ids = attached(&mut c);
        c.chat_result(
            0,
            ResultView::ChipProgress {
                chip: ids[0],
                sent: 3 << 20,
                total: 8 << 20,
            },
        );
        c.chat_result(0, uploaded(ids[1], "f1"));
        c.chat_result(
            0,
            ResultView::ChipFailed {
                chip: ids[2],
                refusal: Refusal::TooLarge,
            },
        );
        c.panel.stop = Some(Hit::Chip(1, crate::composer::chips::Part::Remove));
        let mut surface = Surface::new(w, h);
        c.draw(&mut surface);
        crate::room_header::preview(&surface, &format!("thread-chips-{w}"));
    }
}

/// Tomorrow at 9:00, where the popover starts without a time.
fn tomorrow_at_nine() -> stellarr_client::chat_ops::agenda::clock::Timestamp {
    use stellarr_client::chat_ops::agenda::clock::{self, Timestamp};
    let zone = clock::zone();
    let today = clock::wall(Timestamp::now(), &zone).date;
    clock::instant_at(clock::add_days(today, 1), 9, 0, &zone).unwrap()
}
/// Tabs to the popover's Zaplanuj and presses it.
fn confirm_time(c: &mut ChatScene) {
    use crate::chat_ops::agenda::when::Spot;
    for _ in 0..8 {
        if c.later_when().expect("the popover").focus == Spot::Confirm {
            break;
        }
        c.event(Event::Tab { reverse: false }, 0);
    }
    c.event(Event::Key(Key::Enter), 0);
    assert!(c.later_when().is_none());
}
/// The reply the thread's field sent for later, and the number its answer
/// comes back under.
fn sent_later(c: &mut ChatScene) -> (u64, Op) {
    match c.take_action() {
        Some(Action::Chat(0, Op::Tagged(tag, op))) => match *op {
            Op::ThreadPost(root, op) if root == "0" => (tag, *op),
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    }
}
fn tagged(tag: u64, view: ResultView) -> ResultView {
    ResultView::Tagged(tag, Box::new(view))
}
/// The reader's buttons and field as a screen reader hears them, by the
/// number of their stop.
fn thread_nodes(c: &ChatScene) -> Vec<(usize, accesskit::Node)> {
    use crate::accessibility::{Snapshot, Target};
    Snapshot::new(1., None, Some(c))
        .items
        .into_iter()
        .filter_map(|i| match *i.target() {
            Target::Thread(n) => Some((n, i.node)),
            _ => None,
        })
        .collect()
}
/// The stop named `name`, and its node.
fn heard<'a>(
    nodes: &'a [(usize, accesskit::Node)],
    name: &str,
) -> Option<(usize, &'a accesskit::Node)> {
    nodes
        .iter()
        .find(|(_, n)| n.label() == Some(name))
        .map(|(i, n)| (*i, n))
}

#[test]
fn a_command_gives_the_reply_a_time_that_its_send_schedules() {
    use crate::chat_ops::agenda::when;
    use stellarr_client::chat_ops::agenda::{Request, View, clock};
    crate::language::sign_in(crate::language::Locale::Pl);
    let mut seen = [false; 2];
    for expanded in [false, true] {
        let mut c = scene(1440, 900);
        c.rooms[0].draft.insert("channel");
        load(&mut c, expanded, 3);
        c.event(Event::Text("Lunch".into()), 0);
        c.run_named("schedule");
        // The popover stands over the thread's field, 20 px off the panel's
        // edge, and the reader under it is out of reach.
        assert!(!c.tools.is_open());
        let card = c.later_when_card().expect("the popover");
        let laid = c.thread_box(c.thread_rect());
        assert_eq!(
            card.frame.y + card.frame.height as i32,
            c.thread_field_top(&laid) - 16
        );
        assert_eq!(
            card.frame.x + card.frame.width as i32,
            laid.frame.x + laid.frame.width as i32 - 4
        );
        assert!(thread_nodes(&c).is_empty());
        // Zaplanuj gives the reply its time; nothing goes, the words stay
        // and the keys are back in the thread's field.
        confirm_time(&mut c);
        assert!(c.take_action().is_none());
        assert_eq!(c.thread_later_at(), Some(tomorrow_at_nine()));
        assert_eq!(c.thread_caption(), "Lunch");
        assert!(c.panel.focused && c.panel.stop.is_none());
        assert!(c.room().send_at.is_none(), "the channel's draft keeps none");
        // The chip in the row where the box has room, on a strip over it
        // where it does not; the send button says Zaplanuj.
        let laid = c.thread_box(c.thread_rect());
        let (chip, remove) = laid.time.expect("the chip");
        assert!(chip.contains(remove.x, remove.y));
        let wide = laid.frame.width >= when::ROOM_FOR_TIME;
        seen[usize::from(wide)] = true;
        if wide {
            assert!(laid.frame.contains(chip.x, chip.y) && chip.x < laid.text.x);
            assert!(laid.lead.x + (laid.lead.width as i32) <= chip.x);
            assert_eq!(laid.top(), laid.frame.y);
        } else {
            assert_eq!(chip.y, laid.frame.y - when::STRIP);
            assert_eq!(laid.top(), laid.frame.y - when::STRIP);
        }
        let send = laid.send.expect("the send button");
        assert_eq!(send.width, when::later_width());
        assert!(
            laid.slots
                .iter()
                .all(|(_, s)| s.x + (s.width as i32) <= send.x)
        );
        assert!(laid.text.x + laid.text.width as i32 <= send.x);
        let nodes = thread_nodes(&c);
        assert!(heard(&nodes, web!("composer.schedule.remove")).is_some());
        let (_, send) = heard(&nodes, web!("composer.schedule.send")).expect("Zaplanuj");
        assert_eq!(send.has_popup(), Some(accesskit::HasPopup::Menu));
        c.draw(&mut Surface::new(1440, 900));
        // Enter schedules the words at the time as a reply to the thread's
        // first message; one at a time, and only a saved one takes the
        // words and the time from the field.
        c.event(Event::Key(Key::Enter), 0);
        let (tag, op) = sent_later(&mut c);
        let minute = clock::utc_minute(tomorrow_at_nine());
        assert!(matches!(
            op,
            Op::Agenda(Request::Save(text, at)) if text == "Lunch" && at == minute
        ));
        c.event(Event::Key(Key::Enter), 0);
        assert!(c.take_action().is_none(), "one at a time");
        let saved = View::Changed("Zapisano wiadomość", Request::AccountQueue);
        c.chat_result(0, tagged(tag, ResultView::Agenda(saved)));
        assert!(
            c.take_action().is_none(),
            "the hub's row brings it to the bar"
        );
        assert_eq!(c.thread_caption(), "");
        assert!(c.thread_later_at().is_none());
        assert!(c.thread_box(c.thread_rect()).time.is_none());
        assert_eq!(c.room().draft.body, "channel");
    }
    assert_eq!(seen, [true, true], "both places of the chip");
}

#[test]
fn a_refused_thread_time_keeps_the_reply_and_its_cross_drops_the_time() {
    use stellarr_client::chat_ops::agenda::clock::Timestamp;
    crate::language::sign_in(crate::language::Locale::Pl);
    let mut c = scene(1440, 900);
    load(&mut c, false, 3);
    c.event(Event::Text("Lunch".into()), 0);
    let error = |c: &ChatScene| c.panel.reader.as_ref().unwrap().error.clone();
    // Passed already: refused over the field, nothing sent.
    let now = Timestamp::now().as_millisecond();
    let passed = Timestamp::from_millisecond(now - 60_000).unwrap();
    c.timing.threads.insert((0, "0".into()), passed);
    c.fit_thread();
    c.event(Event::Key(Key::Enter), 0);
    assert!(c.take_action().is_none());
    assert_eq!(error(&c).as_deref(), Some(web!("composer.schedule.passed")));
    // Another answer of the room settles nothing; its own refusal keeps
    // the words and the time, and says why over the field.
    let at = tomorrow_at_nine();
    c.timing.threads.insert((0, "0".into()), at);
    c.fit_thread();
    c.event(Event::Key(Key::Enter), 0);
    let (tag, _) = sent_later(&mut c);
    c.chat_result(0, ResultView::Error("offline"));
    assert!(c.sending_later(&thread_place()));
    c.chat_result(0, tagged(tag + 1, ResultView::Error("offline")));
    assert!(c.sending_later(&thread_place()));
    c.chat_result(0, tagged(tag, ResultView::Error("offline")));
    assert!(!c.sending_later(&thread_place()));
    assert_eq!(c.thread_caption(), "Lunch");
    assert_eq!(c.thread_later_at(), Some(at));
    let other = web!("composer.schedule.refused.other");
    assert_eq!(error(&c).as_deref(), Some(other));
    // Its × comes after the bar and before the plus on the strip over a
    // narrow box, as the channel's does.
    let nodes = thread_nodes(&c);
    let (cross, _) = heard(&nodes, web!("composer.schedule.remove")).expect("the ×");
    let plus = heard(&nodes, web!("composer.commands.open")).map(|(i, _)| i);
    assert_eq!(plus, Some(cross + 1));
    // A press on it drops the time and gives the keys to the words; the
    // next Enter posts the reply at once.
    let (_, remove) = c.thread_box(c.thread_rect()).time.unwrap();
    click(
        &mut c,
        remove.x + remove.width as i32 / 2,
        remove.y + remove.height as i32 / 2,
    );
    assert!(c.thread_later_at().is_none());
    assert_eq!(error(&c), None);
    assert!(c.panel.focused && c.panel.stop.is_none());
    assert_eq!(c.thread_caption(), "Lunch");
    // The keyboard reaches it too.
    c.timing.threads.insert((0, "0".into()), at);
    c.fit_thread();
    assert!(c.focus_thread_stop(cross));
    assert_eq!(c.panel.stop, Some(Hit::DropTime));
    c.event(Event::Key(Key::Enter), 0);
    assert!(c.thread_later_at().is_none());
    c.event(Event::Key(Key::Enter), 0);
    assert!(matches!(
        c.take_action(),
        Some(Action::Reply(0, root, text)) if root == "0" && text == "Lunch"
    ));
}

#[test]
fn the_thread_send_button_offers_the_send_later_menu() {
    use crate::chat_ops::agenda::send_menu::presets;
    use stellarr_client::chat_ops::agenda::clock::{self, Timestamp};
    crate::language::sign_in(crate::language::Locale::Pl);
    let mut c = scene(1440, 900);
    load(&mut c, false, 3);
    c.event(Event::Text("Lunch".into()), 0);
    // A reader hears that the button opens a menu, closed for now.
    let nodes = thread_nodes(&c);
    let (_, send) = heard(&nodes, web!("composer.send")).expect("the send button");
    assert_eq!(send.has_popup(), Some(accesskit::HasPopup::Menu));
    assert_eq!(send.is_expanded(), Some(false));
    // A right click on it opens the menu from its top right corner, as the
    // web's: up, and to the right while the window has room there.
    let button = c.thread_send_rect().unwrap();
    c.event(Event::Move(button.x + 4, button.y + 4), 0);
    c.event(Event::Secondary, 0);
    let layout = c.later_menu_layout().expect("the menu");
    assert_eq!(layout.card.x, button.x + button.width as i32);
    let over = crate::context_menu::reach(layout.card.height);
    assert_eq!(layout.card.y + layout.card.height as i32, button.y + over);
    assert!(thread_nodes(&c).is_empty(), "the reader is out of reach");
    // The first preset gives the reply its time; nothing is sent.
    let offered = presets(Timestamp::now(), &clock::zone());
    c.event(Event::Key(Key::Enter), 0);
    assert!(c.later_menu_layout().is_none());
    assert!(c.take_action().is_none());
    assert_eq!(c.thread_later_at(), Some(offered[0].1));
    assert_eq!(c.thread_caption(), "Lunch");
    assert!(c.room().send_at.is_none());
    // The menu key on the button opens it too; Wybierz termin… opens the
    // popover on the reply's time, and Escape keeps the time.
    let nodes = thread_nodes(&c);
    let (send, _) = heard(&nodes, web!("composer.schedule.send")).unwrap();
    assert!(c.focus_thread_stop(send));
    c.event(Event::Key(Key::Menu), 0);
    assert!(c.later_menu_layout().is_some());
    c.event(Event::Key(Key::End), 0);
    c.event(Event::Key(Key::Enter), 0);
    assert!(c.later_menu_layout().is_none());
    let picked = c.later_when().expect("the popover").picker.at();
    assert_eq!(picked, Some(offered[0].1));
    c.event(Event::Key(Key::Escape), 0);
    assert!(c.later_when().is_none());
    assert!(c.panel.reading(), "Escape closes only the popover");
    assert_eq!(c.thread_later_at(), Some(offered[0].1));
    assert!(c.panel.focused && c.panel.stop.is_none());
    // With nothing to send there is no button and no menu.
    c.threads.drafts.clear();
    c.fit_thread();
    assert!(c.thread_send_rect().is_none());
    c.panel.stop = Some(Hit::Send);
    c.event(Event::Key(Key::Menu), 0);
    assert!(c.later_menu_layout().is_none());
}

#[test]
fn a_press_beside_what_the_threads_field_opened_lands() {
    crate::language::sign_in(crate::language::Locale::Pl);
    let mut c = scene(1440, 900);
    load(&mut c, false, 30);
    c.event(Event::Text("Lunch".into()), 0);
    let laid = c.thread_box(c.thread_rect());
    let send = laid.send.unwrap();
    let (_, aa) = *laid.slots.iter().find(|s| s.0 == Control::Format).unwrap();
    let bar = |c: &ChatScene| c.panel.reader.as_ref().unwrap().format;
    for month in [false, true] {
        c.event(Event::Move(send.x + 4, send.y + 4), 0);
        if month {
            c.open_later_when()
        } else {
            c.event(Event::Secondary, 0);
        }
        assert!(c.timing_open());
        click(&mut c, aa.x + 4, aa.y + 4);
        assert!(!c.timing_open() && bar(&c));
        // The bar goes with a press in the words, and with one outside the
        // panel.
        let (x, y) = if month {
            (c.geometry.viewport.x + 4, c.geometry.viewport.y + 4)
        } else {
            (laid.text.x + 4, laid.text.y + 4)
        };
        click(&mut c, x, y);
        assert!(!bar(&c));
    }
    // The wheel beside the month turns the replies, and it stays.
    c.open_later_when();
    let turned = |c: &ChatScene| c.panel.reader.as_ref().unwrap().timeline.offset();
    let (body, before) = (c.thread_body(), turned(&c));
    c.event(Event::Move(body.x + 4, body.y + 4), 0);
    c.event(Event::Scroll(-60), 0);
    assert!(before - turned(&c) == 60 && c.later_when().is_some());
    c.event(Event::Key(Key::Escape), 0);
    // The menu closes under a pointer that has not moved since.
    c.event(Event::Move(send.x + 4, send.y + 4), 0);
    c.event(Event::Secondary, 0);
    assert!(c.timing_open());
    c.event(Event::Down, 0);
    assert!(!c.timing_open());
    // With it gone, a right click is judged where the pointer is now.
    c.event(Event::Secondary, 0);
    assert!(c.timing_open());
    c.event(Event::Move(aa.x + 4, aa.y + 4), 0);
    c.event(Event::Secondary, 0);
    assert!(!c.timing_open());
}

/// A slider in the channel holds the press by itself, and the thread loses
/// its bar and the keys to it all the same.
#[test]
fn a_press_on_a_player_beside_the_thread_closes_its_formatting_bar() {
    use crate::chat_ops::{ClipPart, clip_tests};
    let mut c = scene(1440, 900);
    clip_tests::held(&mut c);
    let sound = clip_tests::upload("a", "audio/mpeg", false);
    clip_tests::post(&mut c, vec![vec![sound]]);
    load(&mut c, false, 3);
    c.show_thread_format(true);
    let volume = Control::Clip(0, 0, ClipPart::Volume);
    let mut parts = c.clip_controls(0).into_iter();
    let (_, r) = parts.find(|(part, _)| *part == volume).unwrap();
    click(&mut c, r.x + 2, r.y + 2);
    assert_eq!(c.focus.focused, Some(volume));
    assert!(c.panel.reading() && !c.panel.focused);
    assert!(!c.panel.reader.as_ref().unwrap().format);
}

#[test]
fn the_popover_and_the_menu_go_with_the_thread_they_opened_for() {
    crate::language::sign_in(crate::language::Locale::Pl);
    for menu in [false, true] {
        let mut c = scene(1440, 900);
        load(&mut c, false, 3);
        c.event(Event::Text("Lunch".into()), 0);
        if menu {
            let button = c.thread_send_rect().unwrap();
            c.event(Event::Move(button.x + 4, button.y + 4), 0);
            c.event(Event::Secondary, 0);
            assert!(c.later_menu_layout().is_some());
        } else {
            c.open_later_when();
            assert!(c.later_when().is_some());
        }
        // The thread's first message is deleted under them: the reader
        // closes and neither turns to the channel's field.
        c.thread_changed(0, ThreadChange::Removed("0".into()));
        assert!(!c.panel.reading());
        assert!(c.later_when().is_none() && c.later_when_card().is_none());
        assert!(c.later_menu_layout().is_none());
        c.event(Event::Key(Key::Enter), 0);
        assert!(c.room().send_at.is_none());
        assert!(c.later_when().is_none() && c.later_menu_layout().is_none());
    }
}

#[test]
fn the_command_sheet_goes_with_the_thread_it_opened_from() {
    let mut c = scene(320, 700);
    c.rooms[0].draft.insert("channel");
    load(&mut c, false, 3);
    c.event(Event::Text("reply".into()), 0);
    c.open_commands();
    assert!(c.plus_open());
    // The thread's first message is deleted under it. What was to be chosen
    // had the reply's words with it, and the channel has its own.
    c.thread_changed(0, ThreadChange::Removed("0".into()));
    assert!(!c.plus_open() && !c.suggesting());
    c.event(Event::Tab { reverse: true }, 0);
    c.event(Event::Key(Key::Enter), 0);
    assert_eq!(c.room().draft.body, "channel");
}

#[test]
#[ignore = "writes thread time previews to STELLARR_PREVIEW_DIR"]
fn preview_thread_time() {
    crate::language::sign_in(crate::language::Locale::Pl);
    let shot = |c: &ChatScene, name: &str| {
        let g = &c.geometry;
        let mut surface = Surface::new(g.w, g.h);
        c.draw(&mut surface);
        crate::room_header::preview(&surface, name);
    };
    for (w, h, expanded) in [(1280, 800, false), (1440, 900, true), (420, 760, true)] {
        let mut c = scene(w, h);
        load(&mut c, expanded, 3);
        c.take_scheduled(waiting_rows());
        c.event(Event::Text("Do zobaczenia jutro".into()), 0);
        c.event(Event::Drop("trasa.gpx".into()), 0);
        let ids = attached(&mut c);
        c.chat_result(0, crate::composer::chips::uploaded(ids[0], "f1"));
        c.timing.threads.insert((0, "0".into()), tomorrow_at_nine());
        c.fit_thread();
        shot(&c, &format!("thread-time-{w}"));
        c.open_later_when();
        shot(&c, &format!("thread-time-popover-{w}"));
        c.event(Event::Key(Key::Escape), 0);
        c.panel.stop = Some(Hit::Send);
        c.event(Event::Key(Key::Menu), 0);
        shot(&c, &format!("thread-time-menu-{w}"));
    }
}

/// A point on message `n`'s words in the open thread.
fn words(c: &ChatScene, n: usize) -> (i32, i32) {
    let e = c.thread_front().unwrap().entry_rect(n);
    (e.x + 40, e.y + 6)
}
/// The buttons of the toolbar over message `n`.
fn bar(c: &ChatScene, n: usize) -> Vec<(crate::transcript::Button, Rect)> {
    c.bar_over(&c.thread_front().unwrap(), n).unwrap().1
}

/// The names of the open message menu's entries, and the lit one.
fn menu_names(c: &ChatScene) -> (Vec<&'static str>, Option<&'static str>) {
    let (_, items) = c.message_menu_nodes().unwrap();
    let lit = items.iter().find(|i| i.3).map(|i| i.2);
    (items.iter().map(|i| i.2).collect(), lit)
}

#[test]
fn a_covering_thread_keeps_the_channel_under_it_out_of_reach() {
    let mut c = scene(1440, 900);
    let posts = rows(12).into_iter().map(Arc::new).collect::<Vec<_>>();
    c.snapshot(
        0,
        posts.iter().map(|m| Message {
            raw: Some(m),
            id: &m.id,
            name: &m.author.display_name,
            author_id: &m.author.id,
            created_at: &m.created_at,
            own: false,
            edited: false,
            likes: 0,
            liked: false,
            reply: None,
            content: &m.content,
        }),
        false,
    );
    // The full-width reader lies over the whole channel; above its two
    // messages there is a channel message under it.
    load(&mut c, true, 2);
    assert_eq!(c.panel_rect().x, c.geometry.viewport.x);
    let b = c.thread_body();
    let first = c.thread_front().unwrap().row_y(0);
    let (x, y) = c
        .room()
        .timeline
        .visible()
        .map(|i| c.entry_rect(i))
        .map(|r| (r.x + 120, r.y + r.height as i32 / 2))
        .find(|&(x, y)| b.contains(x, y) && y < first - 8)
        .unwrap();
    // The menu of a thread message follows the pointer there, and the
    // channel's toolbar does not wake under the reader.
    let (rx, ry) = words(&c, 1);
    c.event(Event::Move(rx, ry), 0);
    c.event(Event::Secondary, 0);
    assert!(c.message_menu_nodes().is_some());
    c.event(Event::Move(x, y), 0);
    assert_eq!(c.toolbar_rows(), [None; 2]);
    // A right click there has no thread message under it, and raises no
    // menu for the channel's.
    c.event(Event::Secondary, 0);
    assert!(c.message_menu_nodes().is_none());
}

#[test]
fn a_thread_message_opens_the_channels_message_menu() {
    let mut c = scene(1440, 900);
    load(&mut c, false, 4);
    // Emil's reply: answered and copied, nothing of his to delete. The
    // thread it would open is the one it is in. A right click moves the
    // menu there from the message it was open for.
    for n in [3, 1] {
        let (x, y) = words(&c, n);
        c.event(Event::Move(x, y), 0);
        c.event(Event::Secondary, 0);
    }
    assert_eq!(
        menu_names(&c),
        (
            vec![
                web!("message.action.reply"),
                web!("message.action.copyText")
            ],
            Some(web!("message.action.reply"))
        )
    );
    for key in [Key::Down, Key::Enter] {
        c.event(Event::Key(key), 0);
    }
    assert_eq!(
        c.take_action(),
        Some(Action::Copy("Ja! Spotkajmy się o 20:30.".into()))
    );
    assert!(c.message_menu_nodes().is_none());
    // Your own reply is yours to rewrite, and to delete after the same
    // question.
    let (x, y) = words(&c, 3);
    c.event(Event::Move(x, y), 0);
    c.event(Event::Secondary, 0);
    assert_eq!(
        menu_names(&c).0,
        [
            web!("message.action.reply"),
            web!("message.action.edit"),
            web!("message.action.copyText"),
            web!("message.action.deleteMessage")
        ]
    );
    for key in [Key::Up, Key::Enter] {
        c.event(Event::Key(key), 0);
    }
    assert!(c.delete_question_open());
    c.event(Event::Tab { reverse: false }, 0);
    c.event(Event::Key(Key::Enter), 0);
    assert!(matches!(c.take_action(), Some(Action::Chat(0, Op::Remove(id))) if id == "3"));
    c.chat_result(0, ResultView::Done);
    assert!(!c.delete_question_open());
    // A moderator pins it from the menu key on the selected reply, and the
    // thread reads the pin back once the server answers.
    let mut granted = vec!["manageMessages".to_owned()];
    granted.extend(["sendMessages", "addReactions", "viewChannel"].map(String::from));
    c.composer_permissions(granted);
    c.event(Event::Move(x, y), 0);
    c.event(Event::Down, 0);
    c.event(Event::Up, 0);
    c.event(Event::Key(Key::Up), 0);
    c.event(Event::Key(Key::Menu), 0);
    let (names, lit) = menu_names(&c);
    assert_eq!(lit, Some(web!("message.action.reply")));
    assert!(names.contains(&web!("message.action.pinMessage")));
    let pin = names
        .iter()
        .position(|n| *n == web!("message.action.pinMessage"))
        .unwrap();
    for _ in 0..pin {
        c.event(Event::Key(Key::Down), 0);
    }
    c.event(Event::Key(Key::Enter), 0);
    assert!(matches!(c.take_action(), Some(Action::Chat(0, Op::Pin(id, true))) if id == "3"));
    c.panel.reader.as_mut().unwrap().dirty = false;
    c.chat_result(0, ResultView::Done);
    assert!(c.panel.reader.as_ref().unwrap().dirty);
    assert!(!c.tools.is_open());
    // Answering from the menu is answering the thread: its field.
    c.event(Event::Key(Key::Up), 0);
    c.event(Event::Key(Key::Menu), 0);
    c.event(Event::Key(Key::Enter), 0);
    assert!(c.panel.focused && c.panel.reader.as_ref().unwrap().selected.is_none());
    c.event(Event::Text("ok".into()), 0);
    assert_eq!(c.thread_caption(), "ok");
}

#[test]
fn a_still_pointer_keeps_its_thread_message_through_a_reread_and_a_wheel() {
    let mut c = scene(1440, 900);
    load(&mut c, false, 4);
    let thumbs_up = |c: &mut ChatScene| matches!(c.take_action(), Some(Action::Chat(0, Op::React(id, e, true))) if id == "1" && e == "👍");
    let (x, y) = words(&c, 1);
    c.event(Event::Move(x, y), 0);
    let thumbs = bar(&c, 1)[0].1;
    click(&mut c, thumbs.x + 14, thumbs.y + 14);
    assert!(thumbs_up(&mut c));
    // The thread reads its messages again under the pointer resting on
    // the thumb: the toolbar stays, and the next press is the same one.
    c.chat_result(0, ResultView::Done);
    c.thread_result(ResultView::Thread("0".into(), rows(4)));
    assert_eq!(c.thread_toolbar_rows(), [None, Some(1)]);
    c.event(Event::Down, 0);
    c.event(Event::Up, 0);
    assert!(thumbs_up(&mut c));
    // A wheel moves the messages under a still pointer: the toolbar goes
    // to the one there now.
    let mut c = scene(1440, 900);
    load(&mut c, false, 30);
    let n = c.panel.reader.as_ref().unwrap().timeline.visible().end - 2;
    let (x, y) = words(&c, n);
    c.event(Event::Move(x, y), 0);
    assert_eq!(c.thread_toolbar_rows(), [None, Some(n)]);
    let t = c.panel.reader.as_ref().unwrap();
    let step = t.timeline.row_y(n) - t.timeline.row_y(n - 3);
    c.event(Event::Scroll(-step), 0);
    assert_eq!(c.thread_toolbar_rows(), [None, Some(n - 3)]);
}

#[test]
fn the_channels_toolbar_hangs_over_the_thread_message_under_the_pointer() {
    use crate::transcript::{Button, Source};
    let mut c = scene(1440, 900);
    load(&mut c, false, 4);
    let b = c.thread_body();
    let (x, y) = words(&c, 1);
    c.event(Event::Move(x, y), 0);
    assert_eq!(c.thread_toolbar_rows(), [None, Some(1)]);
    let kinds = |c: &ChatScene, n: usize| -> Vec<Button> {
        bar(c, n).into_iter().map(|(k, _)| k).collect()
    };
    assert_eq!(
        kinds(&c, 1),
        [
            Button::Quick(0),
            Button::Quick(1),
            Button::Quick(2),
            Button::Pick,
            Button::Reply
        ]
    );
    // Your own adds rewriting and deleting. Neither opens the thread it
    // is in.
    let (x, y) = words(&c, 3);
    c.event(Event::Move(x, y), 0);
    assert_eq!(c.thread_toolbar_rows(), [None, Some(3)]);
    assert_eq!(
        kinds(&c, 3)[4..],
        [Button::Reply, Button::Edit, Button::Delete]
    );
    // The pointer keeps it on its way up to the pill over the name line.
    let own = bar(&c, 3);
    let thumbs = own[0].1;
    click(&mut c, thumbs.x + 14, thumbs.y + 14);
    assert!(
        matches!(c.take_action(), Some(Action::Chat(0, Op::React(id, e, true))) if id == "3" && e == "👍")
    );
    c.panel.reader.as_mut().unwrap().dirty = false;
    c.chat_result(0, ResultView::Done);
    assert!(c.panel.reader.as_ref().unwrap().dirty);
    // The smiley opens the picker for that message and closes it again.
    let pick = own[3].1;
    click(&mut c, pick.x + 14, pick.y + 14);
    assert_eq!(c.engaged(), Some((Source::Thread, "3")));
    assert_eq!(c.thread_toolbar_rows(), [None, Some(3)]);
    click(&mut c, pick.x + 14, pick.y + 14);
    assert!(c.engaged().is_none());
    // Off the messages it goes.
    c.event(Event::Move(b.x + 4, b.y + b.height as i32 + 30), 0);
    assert_eq!(c.thread_toolbar_rows(), [None, None]);
    // A phone keeps the dots instead.
    let mut c = scene(680, 900);
    load(&mut c, true, 4);
    let (x, y) = words(&c, 1);
    c.event(Event::Move(x, y), 0);
    assert_eq!(c.thread_toolbar_rows(), [None, None]);
}

#[test]
fn a_phones_dots_open_the_channels_action_sheet_on_a_thread_message() {
    use crate::transcript::Source;
    let mut c = scene(680, 900);
    load(&mut c, true, 4);
    let dots = |c: &ChatScene, n: usize| {
        let r = c.thread_front().unwrap().dots(n);
        (r.x + 20, r.y + 16)
    };
    // Your own reply: a reaction, an answer, rewriting or deleting it.
    let (x, y) = dots(&c, 3);
    click(&mut c, x, y);
    c.press_sheet_action(web!("message.action.edit"));
    assert!(c.action_sheet_nodes().is_none());
    assert!(c.panel.reader.as_ref().unwrap().rows[3].edit.is_some());
    c.event(Event::Key(Key::Escape), 0);
    assert!(c.panel.reader.as_ref().unwrap().rows[3].edit.is_none());
    click(&mut c, x, y);
    c.press_sheet_action(web!("message.action.delete"));
    assert!(c.action_sheet_nodes().is_none() && c.delete_question_open());
    c.event(Event::Key(Key::Escape), 0);
    assert!(!c.delete_question_open());
    // The first raises the picker for that message.
    click(&mut c, x, y);
    c.press_sheet_action(web!("message.action.chooseReaction"));
    assert_eq!(c.engaged(), Some((Source::Thread, "3")));
    c.event(Event::Key(Key::Escape), 0);
    // Answering hands the keyboard to the thread's field.
    click(&mut c, x, y);
    c.panel.focused = false;
    c.press_sheet_action(web!("message.action.reply"));
    assert!(c.panel.focused && c.action_sheet_nodes().is_none());
}

#[test]
fn a_thread_message_is_rewritten_in_place_with_the_channels_editor() {
    use crate::transcript::Button;
    let mut c = scene(1440, 900);
    load(&mut c, false, 4);
    let reader = |c: &ChatScene| -> (bool, bool, bool) {
        let t = c.panel.reader.as_ref().unwrap();
        let edit = t.rows[3].edit.as_ref();
        (
            edit.is_some(),
            edit.is_some_and(|e| e.saving()),
            t.edit_keys,
        )
    };
    // Your own reply's toolbar opens the editor in its words' place, and
    // the editor takes the keys.
    let (x, y) = words(&c, 3);
    c.event(Event::Move(x, y), 0);
    let own = bar(&c, 3);
    let pen = own.iter().find(|(k, _)| *k == Button::Edit).unwrap().1;
    let before = c.panel.reader.as_ref().unwrap().timeline.height(3);
    click(&mut c, pen.x + 14, pen.y + 14);
    assert_eq!(reader(&c), (true, false, true));
    assert!(c.panel.reader.as_ref().unwrap().timeline.height(3) > before);
    // The keys write in the editor: the field keeps no caret, and words
    // being composed stand over the editor.
    let area = c.thread_edit_field(3).unwrap();
    let (r, words_there) = c.thread_editor().unwrap();
    assert_eq!(r, area);
    assert_eq!(words_there.unwrap().body, "Kto idzie dziś na nocny spacer?");
    assert!(!c.thread_field_keys());
    let (_, ime) = c.ime_position().unwrap();
    assert!((area.y..=area.y + area.height as i32 + 22).contains(&ime));
    // A drag from its first letter past its last marks them all.
    let low = area.y + area.height as i32 - 4;
    c.event(Event::Move(area.x, area.y + 4), 0);
    c.event(Event::Down, 0);
    c.event(Event::Move(area.x + area.width as i32, low), 0);
    c.event(Event::Up, 0);
    let t = c.panel.reader.as_ref().unwrap();
    let draft = &t.rows[3].edit.as_ref().unwrap().draft;
    assert_eq!(draft.selection(), 0..draft.body.len());
    c.event(Event::Key(Key::End), 0);
    c.event(Event::Text(" Jasne!".into()), 0);
    assert_eq!(c.thread_caption(), "");
    // A refresh keeps it open; Enter saves.
    c.thread_result(ResultView::Thread("0".into(), rows(4)));
    c.event(Event::Key(Key::Enter), 0);
    assert_eq!(
        c.take_action(),
        Some(Action::Edit(
            0,
            "3".into(),
            "Kto idzie dziś na nocny spacer? Jasne!".into()
        ))
    );
    assert_eq!(reader(&c), (true, true, true));
    // A refusal keeps the words; the next answer closes it and the thread
    // reads its messages again.
    c.finish_send(0, Some("Spróbuj ponownie."));
    assert_eq!(reader(&c), (true, false, true));
    c.event(Event::Key(Key::Enter), 0);
    assert!(matches!(c.take_action(), Some(Action::Edit(0, ..))));
    c.panel.reader.as_mut().unwrap().dirty = false;
    c.finish_send(0, None);
    assert_eq!(reader(&c), (false, false, false));
    assert!(c.panel.reader.as_ref().unwrap().dirty);
    let field = c.thread_box(c.thread_rect()).text;
    click(&mut c, field.x + 4, field.y + 4);
    c.event(Event::Text("ok".into()), 0);
    assert_eq!(c.thread_caption(), "ok");
    // A press in the field takes the keys back from an open editor, and
    // Escape in the editor gives up.
    c.event(Event::Move(x, y), 0);
    let own = bar(&c, 3);
    let pen = own.iter().find(|(k, _)| *k == Button::Edit).unwrap().1;
    click(&mut c, pen.x + 14, pen.y + 14);
    let field = c.thread_box(c.thread_rect()).text;
    click(&mut c, field.x + 4, field.y + 4);
    c.event(Event::Key(Key::End), 0);
    c.event(Event::Text("!".into()), 0);
    assert_eq!(c.thread_caption(), "ok!");
    assert_eq!(reader(&c), (true, false, false));
    assert_eq!(c.thread_editor().unwrap().0, field);
    assert!(c.thread_field_keys());
    let area = c.thread_edit_field(3).unwrap();
    click(&mut c, area.x + 4, area.y + 4);
    c.event(Event::Key(Key::Escape), 0);
    assert_eq!(reader(&c), (false, false, false));
    // Escape while it saves lets the editor go, and the answer is still
    // the edit's: the channel keeps the reply it was writing.
    c.rooms[0].mode = Some(crate::shell::Mode::Reply("1".into(), "Ja!".into()));
    c.event(Event::Move(x, y), 0);
    let own = bar(&c, 3);
    let pen = own.iter().find(|(k, _)| *k == Button::Edit).unwrap().1;
    click(&mut c, pen.x + 14, pen.y + 14);
    c.event(Event::Text("?".into()), 0);
    c.event(Event::Key(Key::Enter), 0);
    assert!(matches!(c.take_action(), Some(Action::Edit(0, ..))));
    c.event(Event::Key(Key::Escape), 0);
    assert_eq!(reader(&c), (false, false, false));
    c.finish_send(0, None);
    assert!(c.rooms[0].mode.is_some());
    assert_eq!(c.thread_caption(), "ok!");
}

/// The thread's editor sends a long edit as the channel's does.
#[test]
fn a_long_edit_in_a_thread_goes_as_code_and_one_too_long_stays() {
    use crate::code::{fenced, languages::Language};
    let mut c = scene(1440, 900);
    load(&mut c, false, 4);
    c.open_thread_edit("3");
    let rewrite = |c: &mut ChatScene, text: String| {
        c.event(Event::Key(Key::SelectAll), 0);
        c.event(Event::Text(text), 0);
        c.event(Event::Key(Key::Enter), 0);
        c.take_action()
    };
    let height = |c: &ChatScene| c.panel.reader.as_ref().unwrap().timeline.height(3);
    c.event(Event::Text("a\n".repeat(20)), 0);
    let before = height(&c);
    assert_eq!(rewrite(&mut c, "a\n".repeat(60_000)), None);
    let t = c.panel.reader.as_ref().unwrap();
    let edit = t.rows[3].edit.as_ref().unwrap();
    assert!(edit.problem().is_some() && !edit.saving());
    assert!(height(&c) > before);
    let code = "fn f() {\n\tg();\n}\n".repeat(1_500);
    let block = fenced(Language::guess(&code).id(), &code);
    let sent = Some(Action::Edit(0, "3".into(), block));
    assert_eq!(rewrite(&mut c, code), sent);
}

#[test]
#[ignore = "writes thread entry previews to STELLARR_PREVIEW_DIR"]
fn preview_thread_entries() {
    use crate::transcript::Button;
    crate::language::sign_in(crate::language::Locale::Pl);
    let shot = |c: &ChatScene, name: &str| {
        let g = &c.geometry;
        let mut surface = Surface::new(g.w, g.h);
        c.draw(&mut surface);
        crate::room_header::preview(&surface, name);
    };
    let mut c = scene(1440, 900);
    load(&mut c, false, 6);
    c.thread_result(ResultView::Thread("0".into(), rich_rows(6)));
    let (x, y) = words(&c, 4);
    c.event(Event::Move(x, y), 0);
    shot(&c, "thread-entry-toolbar");
    let (x, y) = words(&c, 3);
    c.event(Event::Move(x, y), 0);
    c.event(Event::Secondary, 0);
    shot(&c, "thread-entry-menu");
    // A poll is never rewritten: the editor opens on a plain reply.
    let mut c = scene(1440, 900);
    load(&mut c, false, 6);
    let (x, y) = words(&c, 3);
    c.event(Event::Move(x, y), 0);
    let own = bar(&c, 3);
    let pen = own.iter().find(|(k, _)| *k == Button::Edit).unwrap().1;
    click(&mut c, pen.x + 14, pen.y + 14);
    shot(&c, "thread-entry-editor");
    let mut c = scene(680, 900);
    load(&mut c, true, 6);
    c.thread_result(ResultView::Thread("0".into(), rich_rows(6)));
    shot(&c, "thread-entry-phone");
}

/// The web's thread below 1280 px: a drawer over the room's right edge, the
/// whole room only when it is spread or the room is no wider.
#[test]
fn a_thread_below_1280_is_a_drawer_over_the_room() {
    let mut c = scene(1279, 720);
    load(&mut c, false, 3);
    let (r, v) = (c.panel_rect(), c.geometry.view);
    assert_eq!((r.width, r.x), (480, c.geometry.end() - 480));
    assert!(!c.room_covered() && v.width > r.width);
    c.panel.reader.as_mut().unwrap().expanded = true;
    assert_eq!(c.panel_rect().width, v.width);
    assert!(c.room_covered());
    c.panel.reader.as_mut().unwrap().expanded = false;
    c.resize(420, 720);
    assert_eq!((c.panel_rect().x, c.panel_rect().width), (0, 420));
    assert!(c.room_covered());
}

#[test]
fn code_in_a_thread_scrolls_before_the_replies_do() {
    use crate::select::List;
    let mut c = scene(1440, 900);
    load(&mut c, false, 3);
    let mut list = rows(3);
    for m in &mut list {
        m.content = crate::code::fenced("rs", &["let a = 1;"; 40].join("\n"));
    }
    c.thread_result(ResultView::Thread("0".into(), list));
    let timeline = |c: &mut ChatScene, by| {
        let timeline = &mut c.panel.reader.as_mut().unwrap().timeline;
        timeline.scroll_by(by);
        timeline.offset()
    };
    assert_eq!(timeline(&mut c, i64::MIN), 0);
    let words = c.pick_words(List::Thread).unwrap();
    let (x, y) = (words.left + 60, words.row_top(0) + 100);
    c.event(Event::Move(x, y), 0);
    for (now, offset) in [(0, 0), (1000, 30)] {
        c.event(Event::Scroll(if now == 0 { 100_000 } else { 30 }), now);
        assert_eq!(timeline(&mut c, 0), offset, "at {now}");
    }
}
