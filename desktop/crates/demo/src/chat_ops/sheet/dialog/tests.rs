use super::super::tests::{ADMIN, MEMBER, full, next, scene, scoped};
use super::*;
use crate::chat_ops::card::end;
use crate::settings_frame::Scroller;
use stellarr_client::from_json;
use stellarr_ui::motion::Reduce;
mod create;
mod discover;
mod invite;

pub(super) fn card(s: &ChatScene) -> Card<Hit> {
    s.dialog_card().expect("an open dialog")
}
/// Moves over a control, scrolled into view as a person would, and clicks.
pub(super) fn click(s: &mut ChatScene, hit: Hit) {
    let c = card(s);
    let stop = c.find(&hit).unwrap_or_else(|| panic!("no {hit:?}")).clone();
    let by = c.reveal(&stop, s.sheet.scroll) - s.sheet.scroll;
    if by != 0 {
        let v = c.view;
        s.event(Event::Move(v.x + v.width as i32 / 2, v.y + 9), 0);
        s.event(Event::Scroll(by.into()), 0);
    }
    let r = card(s).find(&hit).unwrap().at;
    press(s, r.x + r.width as i32 / 2, r.y + r.height as i32 / 2);
}
pub(super) fn press(s: &mut ChatScene, x: i32, y: i32) {
    s.event(Event::Move(x, y), 0);
    s.event(Event::Down, 0);
    s.event(Event::Up, 0);
}
/// Puts `text` in a field in place of what it held.
fn typed(s: &mut ChatScene, field: Hit, text: &str) {
    click(s, field);
    s.event(Event::Key(Key::SelectAll), 0);
    s.event(Event::Text(text.into()), 0);
}
/// These buttons are a finger's size once one is the pointer, and only then.
fn grow_for_a_finger(s: &mut ChatScene, hits: &[Hit]) {
    for touch in [false, true] {
        s.pointer_coarse(touch);
        for hit in hits {
            let high = card(s).find(hit).unwrap().at.height;
            assert_eq!(high >= 44, touch, "{hit:?}: {high}");
        }
    }
}
/// The lines the card draws in `face`, with where each starts.
fn lines_in(s: &ChatScene, face: Face) -> Vec<(i32, i32, String)> {
    let lines = card(s).pieces.into_iter();
    lines
        .filter_map(|p| match p {
            Piece::Text(x, row, t, f, _) if f == face => Some((x, row.y, t)),
            _ => None,
        })
        .collect()
}
/// The pieces of a card with those it scrolls and moves among them.
fn deep(all: Vec<Piece<Hit>>) -> Vec<Piece<Hit>> {
    let mut out = vec![];
    for p in all {
        match p {
            Piece::Scroll(_, inner) | Piece::Group(_, _, inner) => out.extend(deep(inner)),
            p => out.push(p),
        }
    }
    out
}
/// How far down the card a line is.
fn line(s: &ChatScene, text: &str) -> i32 {
    let words = card(s).words();
    let found = words.iter().find(|(_, t)| t == text);
    found.unwrap_or_else(|| panic!("no {text} in {words:?}")).0
}
fn named(s: &ChatScene) -> Rect {
    card(s).find(&Hit::Field(0)).unwrap().at
}
/// A server with `count` text channels and the category `Głosowe`.
fn crowded(w: u32, h: u32, count: usize) -> ChatScene {
    let mut s = scene(w, h, ADMIN, "me");
    assert!(s.open_channel_create("text", None));
    let mut context = full(ADMIN);
    let one = context.menu.channels[0].clone();
    context.menu.channels = (0..count)
        .map(|i| stellarr_client::chat_ops::admin::Room {
            id: format!("t{i}"),
            name: format!("kanał {i}"),
            ..one.clone()
        })
        .collect();
    s.chat_result(0, ResultView::Admin(Panel::Sheet(context)));
    s
}

#[test]
fn a_channel_is_named_where_it_will_sit() {
    let mut s = scoped(ADMIN, |s| s.open_channel_create("text", None));
    assert_eq!(s.sheet.focus, Some(Hit::Field(0)));
    // The category bears the voice channels' own caption, under theirs.
    let captions = |s: &ChatScene| {
        let words = card(s).words();
        let mut found = words.iter().filter(|(_, t)| t == "GŁOSOWE").map(|w| w.0);
        [found.next().unwrap(), found.next().unwrap()]
    };
    assert_eq!(web!("shell.voiceChannels").to_uppercase(), "GŁOSOWE");
    // Under the text channels, after the one that is there.
    let [voice, _] = captions(&s);
    let at = named(&s).y;
    assert!(line(&s, "ogólny") < at && at < voice);
    s.event(Event::Text("Nowy Kanał  2!".into()), 0);
    assert!(card(&s).says(&tr_fmt!(
        "Powstanie #{}",
        "Will create #{}",
        "Wird erstellt: #{}",
        "nowy-kanał-2"
    )));
    // Its glyph turns it into a voice channel, among the voice ones.
    click(&mut s, Hit::Act(Act::Kind));
    let [voice, section] = captions(&s);
    assert!(voice < named(&s).y && named(&s).y < section);
    // A category's plus takes it there, after the voice channel it has.
    click(&mut s, Hit::Act(Act::Move(Some("g1".into()), "voice")));
    assert!(line(&s, "Przy ognisku") < named(&s).y);
    assert_eq!(s.sheet.focus, Some(Hit::Field(0)));
    // A text channel goes before it.
    click(&mut s, Hit::Act(Act::Kind));
    let [_, section] = captions(&s);
    assert!(section < named(&s).y && named(&s).y < line(&s, "Przy ognisku"));
    click(&mut s, Hit::Act(Act::Kind));
    s.sheet.focus = Some(Hit::Field(0));
    s.event(Event::Key(Key::Enter), 0);
    let Some(Action::Chat(0, Op::Admin(Request::Channel(c)))) = s.take_action() else {
        panic!("no create")
    };
    assert_eq!(c.id, None);
    assert_eq!((c.name.as_str(), c.kind), ("nowy-kanał-2", "voice"));
    assert_eq!(c.section.as_deref(), Some("g1"));
    s.chat_result(
        0,
        ResultView::Admin(Panel::UpdatedChannel(from_json(
            r#"{"id":"c3","name":"nowy-kanał-2","topic":"","kind":"voice","sectionId":"g1"}"#,
        ))),
    );
    assert!(!s.sheet.open);
    // An empty name sends nothing, by the button or by Enter, and Cancel
    // closes.
    let mut s = scoped(ADMIN, |s| s.open_channel_create("voice", Some("g1".into())));
    assert!(card(&s).find(&Hit::Save).unwrap().off);
    click(&mut s, Hit::Save);
    s.event(Event::Key(Key::Enter), 0);
    assert!(s.take_action().is_none() && s.sheet.error.is_empty());
    click(&mut s, Hit::Reset);
    assert!(!s.sheet.open);
}

/// Chrome's place of the sign in the new row, and of the caret's foot: the
/// row begins at 314.81 px, and at 203.44 on a phone.
#[test]
fn a_new_channels_row_stands_as_in_the_browser() {
    for ((w, h), sign, foot) in [((1280, 800), 324, 344), ((420, 720), 217, 237)] {
        let mut s = scene(w, h, ADMIN, "me");
        assert!(s.open_channel_create("text", None));
        // More under the new row than the card has room for.
        let mut context = full(ADMIN);
        let other = context.menu.channels[1].clone();
        let others = (0..20).map(|i| stellarr_client::chat_ops::admin::Room {
            id: format!("v{i}"),
            ..other.clone()
        });
        context.menu.channels.extend(others);
        s.chat_result(0, ResultView::Admin(Panel::Sheet(context)));
        let c = card(&s);
        let hash = deep(c.pieces.clone()).into_iter().find_map(|p| match p {
            Piece::Tile {
                at,
                mark: Mark::Letters(_, face, rest),
                ..
            } => Some(face.line_from(at.y, rest, at.height).top(16, 1.)),
            _ => None,
        });
        assert_eq!(hash, Some(sign), "{w}");
        let (r, entry) = c.entry(&Hit::Field(0)).unwrap();
        assert_eq!(entry.caret_foot(r).1, foot, "{w}");
    }
}

#[test]
fn a_category_is_named_as_its_caption_under_the_others() {
    let mut s = scoped(ADMIN, |s| s.open_section_create());
    let at = named(&s).y;
    assert!(line(&s, "GŁOSOWE") < line(&s, "Przy ognisku"));
    assert!(line(&s, "Przy ognisku") < at && at < line(&s, web!("section.emptyYet")));
    s.event(Event::Text("Gry".into()), 0);
    s.event(Event::Key(Key::Enter), 0);
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Admin(Request::Access(Access::Section(None, name))))) if name == "Gry"
    ));
    s.chat_result(0, made_section());
    assert!(!s.sheet.open);
}
/// The rows of the slice where Chrome draws them, for a server with these
/// categories: the card stands between two pixels, and so does each row.
#[test]
fn a_new_categorys_rows_stand_as_in_the_browser() {
    let page = |w, h| {
        let mut s = scene(w, h, ADMIN, "me");
        assert!(s.open_section_create());
        let mut context = full(ADMIN);
        context.menu.sections = from_json(
            r#"[{"id":"g1","name":"Information"},{"id":"g2","name":"Engineering"},
                {"id":"g3","name":"Community"},{"id":"g4","name":"History & Chill"}]"#,
        );
        context.menu.channels = from_json(
            r#"[{"sectionId":"g1","id":"a","name":"announcements","topic":"","kind":"text"},
                {"sectionId":"g2","id":"b","name":"backend-rust","topic":"","kind":"text"},
                {"sectionId":"g3","id":"c","name":"polski","topic":"","kind":"text"},
                {"sectionId":"g4","id":"d","name":"qa-long-history","topic":"","kind":"text"}]"#,
        );
        s.chat_result(0, ResultView::Admin(Panel::Sheet(context)));
        let drawn = |p: &Piece<Hit>| match p {
            Piece::Text(_, row, text, face, _) if matches!(face.size(), 11 | 13) && text != "#" => {
                Some(row.on(*face).top(face.size(), 1.))
            }
            _ => None,
        };
        let rows: Vec<_> = deep(card(&s).pieces).iter().filter_map(drawn).collect();
        let at = named(&s);
        (rows, (at.y, at.height))
    };
    let (rows, at) = page(1280, 800);
    assert_eq!(rows[..8], [259, 287, 329, 357, 399, 427, 469, 497]);
    // The one that is still empty, and the note under the slice.
    assert_eq!(rows[8..], [575, 590]);
    assert_eq!(at, (534, 31));
    let (rows, at) = page(420, 720);
    // On a phone the sentence under the title is as small.
    assert_eq!(rows[1..9], [148, 176, 218, 246, 288, 316, 358, 386]);
    assert_eq!(rows[9..], [472, 599, 618]);
    assert_eq!(at, (422, 40));
}
fn made_section() -> ResultView {
    ResultView::Admin(Panel::Access(Rules::Section(
        stellarr_client::chat_ops::admin::access::Section {
            id: "g2".into(),
            name: "Gry".into(),
        },
    )))
}

#[test]
fn a_create_dialog_waits_for_what_it_makes() {
    let mut s = scoped(ADMIN, |s| s.open_channel_create("text", None));
    s.event(Event::Text("gry".into()), 0);
    s.event(Event::Key(Key::Enter), 0);
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Admin(Request::Channel(_))))
    ));
    assert!(card(&s).says(web!("channel.creating")));
    // Nothing dismisses it or changes what was sent until the answer.
    s.event(Event::Key(Key::Escape), 0);
    press(&mut s, 4, 4);
    for hit in [Hit::Reset, Hit::Close, Hit::Act(Act::Kind)] {
        assert!(card(&s).find(&hit).unwrap().off, "{hit:?}");
        click(&mut s, hit);
    }
    s.sheet.focus = Some(Hit::Field(0));
    s.event(Event::Text("x".into()), 0);
    s.event(Event::Key(Key::Backspace), 0);
    assert!(s.sheet.open);
    assert_eq!((s.sheet.form.value(0), s.sheet.kind), ("gry", "text"));
    // A refusal shows over the answers until the name changes, and the
    // dialog closes again after it.
    s.chat_result(0, ResultView::Error("Taki kanał już jest."));
    let error = s.sheet.error.clone();
    assert!(s.sheet.open && !error.is_empty());
    assert!(line(&s, web!("channel.placeHow")) < line(&s, &error));
    assert!(line(&s, &error) < line(&s, web!("common.cancel")));
    s.event(Event::Text("x".into()), 0);
    assert!(!card(&s).says(&error));
    s.event(Event::Key(Key::Escape), 0);
    assert!(!s.sheet.open);

    // A category is made the same way.
    let mut s = scoped(ADMIN, |s| s.open_section_create());
    s.event(Event::Text("Gry".into()), 0);
    s.event(Event::Key(Key::Enter), 0);
    assert!(s.take_action().is_some());
    s.event(Event::Key(Key::Escape), 0);
    click(&mut s, Hit::Reset);
    assert!(s.sheet.open);
    s.chat_result(0, made_section());
    assert!(!s.sheet.open);
    assert!(s.live.as_ref().unwrap().notice.contains("Gry"));
}

#[test]
fn the_rail_shows_before_the_read_lands() {
    let mut s = scene(1280, 800, ADMIN, "me");
    let layout = stellarr_client::chat_ops::admin::order::Layout {
        rooms: full(ADMIN).menu.channels,
        sections: full(ADMIN).menu.sections,
    };
    s.navigation(Arc::new(layout), &["c1".into()]);
    assert!(s.open_channel_create("text", None));
    assert!(s.sheet.context.is_none());
    for text in ["Ognisko", "ogólny", "GŁOSOWE", "Przy ognisku"] {
        assert!(card(&s).says(text), "{text}");
    }
    let before = card(&s).at;
    s.chat_result(0, ResultView::Admin(Panel::Sheet(full(ADMIN))));
    assert_eq!(card(&s).at, before);
}

#[test]
fn a_failed_read_leaves_the_create_dialogs_as_they_were() {
    // They draw the rail's own channels, so there is nothing to ask for again.
    let opens: [fn(&mut ChatScene) -> bool; 2] = [
        |s| s.open_channel_create("text", None),
        |s| s.open_section_create(),
    ];
    for open in opens {
        let mut s = scene(1280, 800, ADMIN, "me");
        let layout = stellarr_client::chat_ops::admin::order::Layout {
            rooms: full(ADMIN).menu.channels,
            sections: full(ADMIN).menu.sections,
        };
        s.navigation(Arc::new(layout), &["c1".into()]);
        assert!(open(&mut s));
        assert!(s.take_action().is_some());
        let before = card(&s).at;
        s.chat_result(0, ResultView::Error("Brak połączenia."));
        assert_eq!(card(&s).at, before);
        assert!(s.sheet.error.is_empty() && card(&s).says("GŁOSOWE"));
        s.event(Event::Text("gry".into()), 0);
        s.event(Event::Key(Key::Enter), 0);
        let Some(Action::Chat(0, Op::Admin(sent))) = s.take_action() else {
            panic!("it can no longer be made")
        };
        assert!(matches!(sent, Request::Channel(_) | Request::Access(_)));
    }
}

#[test]
fn the_caret_in_a_field_blinks_while_it_is_let_be() {
    let mut s = scoped(ADMIN, |s| s.open_section_create());
    let mut canvas = Surface::recorder(1280, 800);
    let mut drawn = |s: &ChatScene, now| {
        canvas.frame(now, Reduce::Off);
        canvas.reset();
        s.draw(&mut canvas);
        (canvas.commands().len(), canvas.next_frame())
    };
    s.event(Event::Text("gry".into()), 1000);
    drawn(&s, 1000);
    let (lit, next) = drawn(&s, 1400);
    assert_eq!(next, Some(1500));
    assert_eq!(drawn(&s, 1500), (lit - 1, Some(2000)));
    assert_eq!(drawn(&s, 2000), (lit, Some(2500)));
    // A key lights it anew, and left alone it stops.
    s.event(Event::Key(Key::Left), 2600);
    assert_eq!(drawn(&s, 2600).0, lit);
    assert_eq!(drawn(&s, 12_600), (lit, None));
}

#[test]
fn create_dialogs_are_a_card_or_the_whole_phone() {
    for (w, h) in [(1440, 900), (1000, 700), (768, 900), (767, 900), (390, 844)] {
        for channel in [true, false] {
            let mut s = scene(w, h, ADMIN, "me");
            assert!(if channel {
                s.open_channel_create("text", None)
            } else {
                s.open_section_create()
            });
            s.chat_result(0, ResultView::Admin(Panel::Sheet(full(ADMIN))));
            let c = card(&s);
            let (cancel, make) = (c.find(&Hit::Reset).unwrap(), c.find(&Hit::Save).unwrap());
            // The border of the plain one makes it wider, and the pixel an odd
            // room has over is its own.
            let odd = c.at.width % 2;
            assert_eq!(cancel.at.width, make.at.width + 2 + odd, "{w}");
            assert_eq!(cancel.at.y, make.at.y);
            let phone = w < 768;
            assert_eq!(c.full, phone);
            if phone {
                assert_eq!(c.at, Rect::new(0, 0, w, h));
                assert_eq!(make.at.height, 44);
                // The answers stay by the thumb.
                assert_eq!(foot(make.at), h as i32 - 16);
            } else {
                assert_eq!(c.at.width, 480);
                assert_eq!(make.at.height, 40);
                // As tall as what it holds, in the middle.
                assert_eq!(foot(c.at) - foot(make.at), 25);
                assert!(c.at.height < h - 64, "{w} {}", c.at.height);
                let over = h as i32 - foot(c.at);
                assert!((c.at.y - over).abs() <= 1);
            }
            for stop in &c.stops {
                let r = stop.at;
                assert!(r.x >= c.at.x && r.x + r.width as i32 <= c.at.x + c.at.width as i32);
            }
            s.draw(&mut Surface::new(w, h));
        }
    }
}

#[test]
fn a_phones_fields_are_a_size_up_but_no_bolder() {
    let faces = |w: u32| {
        let mut found = scene(w, 900, MEMBER, "me");
        found.open_server_discovery();
        let mut made = scene(w, 900, MEMBER, "me");
        made.open_server_create();
        let face = |s: &ChatScene, hit: Hit| card(s).entry(&hit).unwrap().1.face;
        [
            face(&found, Hit::Field(LOOSE)),
            face(&found, Hit::Query),
            face(&made, Hit::Field(making::NAME)),
        ]
    };
    let light = |size| Face::new(size, 400);
    assert_eq!(faces(767), [light(16); 3]);
    assert_eq!(faces(768), [light(13), light(13), light(14)]);
}

#[test]
fn a_phone_types_a_new_place_in_larger_letters() {
    for (w, channel, category, tall) in [
        (767, (16, 550), (16, 600), 40),
        (768, (15, 550), (11, 600), 32),
    ] {
        let face = |s: &ChatScene| card(s).entry(&Hit::Field(0)).unwrap().1.face;
        let mut s = scene(w, 900, ADMIN, "me");
        assert!(s.open_channel_create("text", None));
        s.chat_result(0, ResultView::Admin(Panel::Sheet(full(ADMIN))));
        assert_eq!(face(&s), Face::new(channel.0, channel.1));
        let mut s = scene(w, 900, ADMIN, "me");
        assert!(s.open_section_create());
        s.chat_result(0, ResultView::Admin(Panel::Sheet(full(ADMIN))));
        assert_eq!(face(&s), Face::new(category.0, category.1).tracking(80));
        // Its box grows with them, and what follows moves down.
        let at = named(&s);
        assert_eq!(at.height, tall);
        assert!(line(&s, web!("section.emptyYet")) > foot(at));
    }
}

#[test]
fn a_call_leaves_the_dialogs_the_whole_window() {
    for open in [
        ChatScene::open_server_discovery,
        ChatScene::open_server_create,
        ChatScene::open_discord_import,
    ] {
        let mut s = scene(1280, 800, MEMBER, "me");
        open(&mut s);
        let mut before = Surface::new(1280, 800);
        s.draw(&mut before);
        let mut voice = stellarr_client::voice::fixture();
        voice.current = Some(0);
        s.voice = Some(voice);
        s.relayout();
        let mut during = Surface::new(1280, 800);
        s.draw(&mut during);
        // The card, in the middle of both, has not moved.
        let row =
            |s: &Surface| s.pixels()[4 * (400 * 1280 + 280)..4 * (400 * 1280 + 1000)].to_vec();
        assert!(row(&before) == row(&during));
    }
}
#[test]
fn a_long_slice_scrolls_under_the_servers_name() {
    let mut s = crowded(1440, 900, 40);
    let c = card(&s);
    assert!(c.max > 0 && c.wheel.height == 380);
    let name = line(&s, "Ognisko");
    // The plus of a category far down is reached by Tab and shown.
    let far = Hit::Act(Act::Move(Some("g1".into()), "text"));
    while s.sheet.focus.as_ref() != Some(&far) {
        s.event(Event::Tab { reverse: false }, 0);
    }
    let c = card(&s);
    let r = c.find(&far).unwrap().at;
    assert!(r.y >= c.view.y && foot(r) <= foot(c.view));
    assert_eq!(line(&s, "Ognisko"), name);
    // Moved there, the new row is in sight with the keyboard on it.
    s.event(Event::Key(Key::Enter), 0);
    let (c, r) = (card(&s), named(&s));
    assert!(r.y >= c.view.y && foot(r) <= foot(c.view));
    assert_eq!(s.sheet.focus, Some(Hit::Field(0)));
    // On a phone the whole slice scrolls between the head and the answers.
    let s = crowded(390, 844, 40);
    let c = card(&s);
    assert!(c.max > 0 && c.view.height > 500);
}

#[test]
fn the_scrollbar_is_dragged_and_turns_pages() {
    let mut s = crowded(1440, 900, 40);
    let c = card(&s);
    let bar = c.bar(Scroller::Pane).unwrap();
    let (track, thumb) = (bar.track(), bar.thumb());
    let x = track.x + 4;
    s.event(Event::Move(x, thumb.y + 5), 0);
    s.event(Event::Down, 0);
    // Beside it and past its end it still holds.
    s.event(Event::Move(x - 200, 899), 0);
    assert_eq!(s.sheet.scroll, c.max);
    s.event(Event::Up, 0);
    s.event(Event::Move(x, track.y + 1), 0);
    assert_eq!((s.sheet.scroll, s.sheet.open), (c.max, true));
    // A press over the thumb goes back a page.
    s.event(Event::Down, 0);
    s.event(Event::Up, 0);
    assert_eq!(s.sheet.scroll, c.max - track.height as i32 * 7 / 8);
}

#[test]
fn the_page_keys_move_the_list_once_the_field_is_left() {
    let mut s = crowded(1440, 900, 40);
    let c = card(&s);
    let page = smooth::page_step(c.view.height) as i32;
    assert!(page < c.max);
    s.event(Event::Tab { reverse: false }, 0);
    for (key, at) in [
        (Key::End, c.max),
        (Key::PageUp, c.max - page),
        (Key::Home, 0),
        (Key::Down, 40),
    ] {
        s.event(Event::Key(key), 0);
        assert_eq!(s.sheet.scroll, at, "{key:?}");
    }
}

#[test]
fn the_name_is_in_sight_on_opening_and_while_it_is_typed() {
    let opens: [fn(&mut ChatScene) -> bool; 2] = [
        |s| s.open_channel_create("voice", Some("s29".into())),
        |s| s.open_section_create(),
    ];
    let mut menu = full(ADMIN).menu;
    menu.sections = (0..30)
        .map(|i| stellarr_client::chat_ops::admin::access::Section {
            id: format!("s{i}"),
            name: format!("Dział {i}"),
        })
        .collect();
    let seen = |s: &ChatScene| {
        let (c, at) = (card(s), named(s));
        at.y >= c.view.y && foot(at) <= foot(c.view)
    };
    for (w, h) in [(1280, 800), (1200, 480), (390, 844)] {
        for open in opens {
            let mut s = scene(w, h, ADMIN, "me");
            let layout = stellarr_client::chat_ops::admin::order::Layout {
                rooms: menu.channels.clone(),
                sections: menu.sections.clone(),
            };
            s.navigation(Arc::new(layout), &["c1".into()]);
            assert!(open(&mut s));
            assert!(seen(&s), "{w}x{h}");
            // The server's own answer leaves it there.
            let mut context = full(ADMIN);
            context.menu.sections = menu.sections.clone();
            s.chat_result(0, ResultView::Admin(Panel::Sheet(context)));
            assert!(seen(&s), "{w}x{h}");
            // Looked away from, it comes back with the first letter.
            let v = card(&s).view;
            s.event(Event::Move(v.x + v.width as i32 / 2, v.y + 9), 0);
            s.event(Event::Scroll(-9000), 0);
            assert!(!seen(&s), "{w}x{h}");
            s.event(Event::Text("g".into()), 0);
            assert!(seen(&s), "{w}x{h}");
        }
    }
}

#[test]
fn a_press_beside_the_card_closes_it_only_when_it_began_there() {
    let mut s = scoped(ADMIN, |s| s.open_channel_create("text", None));
    let at = card(&s).at;
    // Selecting out of the field and letting go beside the card.
    let r = named(&s);
    s.event(Event::Move(r.x + 5, r.y + 9), 0);
    s.event(Event::Down, 0);
    s.event(Event::Move(at.x - 20, at.y), 0);
    s.event(Event::Up, 0);
    assert!(s.sheet.open);
    press(&mut s, at.x - 20, at.y);
    assert!(!s.sheet.open);
}

#[test]
fn a_field_takes_its_limit_and_the_mouse_and_keys_pick_in_it() {
    let mut s = scoped(ADMIN, |s| s.open_channel_create("text", None));
    s.event(Event::Text("a".repeat(70)), 0);
    assert_eq!(s.sheet.form.value(0).len(), 60);
    s.event(Event::Key(Key::SelectAll), 0);
    s.event(Event::Text("raz dwa".into()), 0);
    // Dragged over from the start past the end, it is all picked and copied.
    let r = named(&s);
    s.event(Event::Move(r.x, r.y + 20), 0);
    s.event(Event::Down, 0);
    s.event(Event::Move(r.x + 200, r.y + 20), 0);
    s.event(Event::Up, 0);
    s.event(Event::Key(Key::Copy), 0);
    assert_eq!(s.take_action(), Some(Action::Copy("raz dwa".into())));
    s.event(Event::Text("trzy".into()), 0);
    assert_eq!(s.sheet.form.value(0), "trzy");
    s.event(Event::Extend(Key::Left), 0);
    s.event(Event::Key(Key::Backspace), 0);
    assert_eq!(s.sheet.form.value(0), "trz");
}

#[test]
fn a_short_dialog_comes_in_and_leaves_over_its_scrim() {
    let mut s = scoped(ADMIN, |s| s.open_channel_create("text", None));
    let mut surface = Surface::recorder(1280, 800);
    let mut opacity = |s: &ChatScene, now: u64| {
        surface.frame(now, Reduce::Off);
        surface.reset();
        s.draw_sheet_dialog(&mut surface);
        let drawn = !surface.commands().is_empty();
        let least = surface
            .layers()
            .iter()
            .map(|l| l.opacity)
            .fold(1., f32::min);
        (drawn, least)
    };
    opacity(&s, 0);
    let (_, half) = opacity(&s, 70);
    assert!(half > 0. && half < 1., "{half}");
    assert_eq!(opacity(&s, 300), (true, 1.));
    s.event(Event::Key(Key::Escape), 0);
    assert!(!s.sheet.open);
    opacity(&s, 1000);
    let (drawn, half) = opacity(&s, 1070);
    assert!(drawn && half < 1., "{half}");
    assert!(!opacity(&s, 1200).0);
    // Nothing of it takes the pointer meanwhile.
    assert_eq!(s.server_sheet_cursor(), Cursor::Default);
}

#[test]
fn a_dialog_left_and_opened_again_does_not_leave_as_well() {
    let mut s = scoped(ADMIN, |s| s.open_channel_create("text", None));
    s.event(Event::Text("gry".into()), 0);
    s.event(Event::Key(Key::Escape), 0);
    assert!(s.open_channel_create("text", None));
    next(&mut s);
    let mut surface = Surface::recorder(1280, 800);
    surface.frame(0, Reduce::Off);
    s.draw_sheet_dialog(&mut surface);
    surface.frame(500, Reduce::Off);
    surface.reset();
    s.draw_sheet_dialog(&mut surface);
    // One scrim and one card.
    let window = Rect::new(0, 0, 1280, 800);
    let scrim = s.appearance.tones.scrim_strong;
    let mut alone = Surface::recorder(1280, 800);
    alone.fill(window, scrim);
    let same = |c: &&stellarr_ui::paint::Command| **c == alone.commands()[0];
    assert_eq!(surface.commands().iter().filter(same).count(), 1);
}

#[test]
fn a_new_channels_answers_grow_for_a_finger() {
    let mut s = scoped(ADMIN, |s| s.open_channel_create("text", None));
    grow_for_a_finger(&mut s, &[Hit::Save, Hit::Reset]);
}
