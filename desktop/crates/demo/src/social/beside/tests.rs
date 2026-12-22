use super::*;
use crate::composer::chips::Part;
use crate::social::composer::dm_plain;
use crate::social::tests::{page, person, state, words_of};
use stellarr_client::voice::{Update, fixture};

/// The conversation with Maja, open, with its call on the stage.
pub(crate) fn call(w: u32, h: u32) -> ChatScene {
    let mut scene = dm_plain(w, h);
    ring(&mut scene);
    scene
}
/// The rail's row of that conversation.
pub(crate) fn row(scene: &ChatScene) -> Rect {
    at(scene, &Button::Run(Op::Read("dm".into(), None))).unwrap()
}
fn ring(scene: &mut ChatScene) {
    let mut voice = fixture();
    let plain = scene.social.current().is_some_and(Conversation::plain);
    voice.call("dm", "Maja Nowak", "maja", !plain);
    scene.voice = Some(voice);
    scene.voice_update(Update::Connected(1));
    scene.shell.media_open = true;
    scene.settle_side();
}
fn arrival(id: &str) -> Message {
    Message {
        id: id.into(),
        channel_id: "dm".into(),
        author: person("maja"),
        content: "Jesteś?".into(),
        created_at: "2026-12-19T19:00:00Z".into(),
        encrypted: None,
        decrypted: false,
        system: None,
        attachments: vec![],
    }
}
/// Input as the window gets it, with the call on the stage.
fn send(scene: &mut ChatScene, e: Event) {
    scene.event(e, 0);
}
fn press(scene: &mut ChatScene, b: Button) {
    let r = at(scene, &b).unwrap();
    let (x, y) = (r.x + 3, r.y + 4);
    for e in [Event::Move(x, y), Event::Down, Event::Up] {
        send(scene, e);
    }
}
fn at(scene: &ChatScene, b: &Button) -> Option<Rect> {
    let mut all = scene.social_buttons().into_iter();
    all.find(|c| c.0 == *b).map(|c| c.1)
}
fn unread(scene: &ChatScene) -> u64 {
    scene.social.current().unwrap().unread
}
fn inside(outer: Rect, r: Rect) -> bool {
    r.intersection(outer) == Some(r)
}
fn right(r: Rect) -> i32 {
    r.x + r.width as i32
}
fn read_op(scene: &mut ChatScene) -> Option<String> {
    match scene.take_action() {
        Some(Action::Social(Op::Mark(id))) => Some(id),
        None => None,
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_chat_takes_a_column_from_1024_and_a_drawer_below() {
    crate::language::sign_in(crate::language::Locale::Pl);
    // Window, the panel's left edge, and the room the call keeps.
    for (w, x, room_end) in [
        (1280, 960, 960),
        (1024, 704, 704),
        (1023, 703, 1023),
        (768, 448, 768),
        (767, 447, 767),
        (360, 56, 360),
    ] {
        let mut scene = call(w, 800);
        // Shut, the call has the whole room and nothing of the conversation
        // is under it.
        assert_eq!(scene.talk_place(), Place::Away, "{w}");
        assert_eq!(scene.room_span().1, w as i32, "{w}");
        assert_eq!(scene.chat_rect(), None);
        for b in [Button::Input, Button::Browse, Button::Emoji] {
            assert_eq!(at(&scene, &b), None, "{w}");
        }
        assert!(at(&scene, &Button::Profile("maja".into())).is_none());
        let toggle = at(&scene, &Button::Chat).expect("the header's button");
        assert!(right(toggle) <= w as i32 && toggle.y + 32 <= room::HEAD);
        press(&mut scene, Button::Chat);
        let panel = scene.chat_rect().unwrap();
        assert_eq!((panel.x, right(panel)), (x, w as i32), "{w}");
        assert_eq!(scene.room_span().1, room_end, "{w}");
        assert_eq!(scene.chat_drawer(), w < 1024, "{w}");
        // The conversation's own field and its close button, all of them in
        // the panel; the field keeps 12 px from the panel's edges.
        for b in [
            Button::Input,
            Button::Browse,
            Button::Emoji,
            Button::HideChat,
        ] {
            let r = at(&scene, &b).unwrap();
            assert!(inside(panel, r), "{w}: {r:?} in {panel:?}");
        }
        // From 768 px up the conversations stay in reach beside the drawer.
        let other = Button::Run(Op::Read("dm".into(), None));
        assert_eq!(at(&scene, &other).is_some(), w >= 768, "{w}");
        let field = at(&scene, &Button::Input).unwrap();
        let edge = i32::from(w >= 1024);
        assert_eq!(field.x - panel.x, 12 + edge, "{w}");
        assert_eq!(right(panel) - right(field), 12 - edge, "{w}");
        // The panel lies over the room, so the header's button is only in
        // reach beside a column.
        assert_eq!(at(&scene, &Button::Chat).is_some(), w >= 1024, "{w}");
        assert_eq!(at(&scene, &Button::Scrim).is_some(), w < 1024, "{w}");
        press(&mut scene, Button::HideChat);
        assert_eq!(scene.talk_place(), Place::Away, "{w}");
    }
}

/// The other person's face has its menu after the name, before they answer
/// and with the microphone off, and the menu leads to their profile. Your own
/// tile has none.
#[test]
fn a_private_calls_face_has_its_menu_after_the_name() {
    crate::language::sign_in(crate::language::Locale::Pl);
    let mut scene = call(1280, 800);
    let dots = |scene: &ChatScene| {
        let all = scene.media_buttons().into_iter();
        let mut dots = all.filter(|b| matches!(b.0, Control::TileMore(_)));
        let one = dots.next().expect("the face's dots");
        assert!(one.0 == Control::TileMore(None) && dots.next().is_none());
        one.1
    };
    let ringing = dots(&scene);
    let room = scene.dm_call_room();
    let middle = room.x + room.width as i32 / 2;
    assert!(
        ringing.x > middle && ringing.x < middle + 120,
        "{ringing:?}"
    );
    scene.voice_update(Update::Roster(stellarr_client::voice::Roster {
        channel_id: "dm".into(),
        sequence: 1,
        participants: vec![stellarr_client::voice::Member {
            user_id: "maja".into(),
            display_name: "Maja Nowak".into(),
            muted: true,
            ..Default::default()
        }],
    }));
    // The mute mark stands between them: half of it moves the name.
    assert_eq!(dots(&scene).x, ringing.x + 7);
    let r = dots(&scene);
    for e in [Event::Move(r.x + 4, r.y + 4), Event::Down, Event::Up] {
        send(&mut scene, e);
    }
    let menu = scene.shell.menu.as_ref().expect("their menu");
    assert_eq!((menu.id.as_str(), menu.at.0), ("maja", r.x + 36));
    assert!(scene.menu_volume("maja").is_some());
    // Down past the volume and its switches to the profile.
    for _ in 0..3 {
        send(&mut scene, Event::Key(Key::Down));
    }
    send(&mut scene, Event::Key(Key::Enter));
    assert!(scene.card_rect().is_some());
    send(&mut scene, Event::Key(Key::Escape));
    assert!(scene.card_rect().is_none() && scene.stage_shown());
    assert!(scene.voice.as_ref().unwrap().current.is_some());
}

/// The stage goes by the room it has left, so beside the open chat it is
/// the one a window that much narrower has.
#[test]
fn the_call_beside_its_chat_is_laid_out_as_in_a_narrower_room() {
    let stage = |scene: &ChatScene| {
        let all = scene.media_buttons().into_iter();
        (
            scene.dm_call_room(),
            all.map(|b| (b.0, b.1)).collect::<Vec<_>>(),
        )
    };
    let mut scene = call(1500, 800);
    let before = stage(&scene);
    press(&mut scene, Button::Chat);
    let beside = stage(&scene);
    assert_ne!(beside, before);
    assert_eq!(beside, stage(&call(1500 - CHAT as u32, 800)));
}

#[test]
fn chat_and_profile_share_the_side_and_end_with_the_call() {
    let mut scene = call(1280, 800);
    scene.shell.layout.dm_profile = Some(true);
    // The profile sits beside the conversation; the call starts without it.
    assert_eq!((scene.call_side(), scene.profile_width()), (None, 0));
    press(&mut scene, Button::Chat);
    assert_eq!(scene.call_side(), Some(Side::Chat));
    press(&mut scene, Button::Who);
    assert_eq!(scene.call_side(), Some(Side::Profile));
    assert_eq!(scene.room_span().1, 1280 - panel::COLUMN);
    assert_eq!(scene.shown_person().unwrap().id, "maja");
    press(&mut scene, Button::Chat);
    assert_eq!((scene.profile_width(), scene.chat_width()), (0, CHAT));
    // The call ends from the other side: the conversation has its room and
    // the profile it kept.
    scene.voice.as_mut().unwrap().select(None);
    scene.settle_side();
    assert_eq!(scene.talk_place(), Place::Room);
    assert_eq!(scene.profile_width(), panel::COLUMN);
    // The next call in the same conversation starts empty again.
    ring(&mut scene);
    assert_eq!(scene.call_side(), None);
}

#[test]
fn a_drawer_shuts_with_the_rail_the_scrim_and_escape() {
    let open = |scene: &mut ChatScene| {
        press(scene, Button::Chat);
        assert!(scene.chat_drawer());
    };
    let mut scene = call(700, 800);
    open(&mut scene);
    send(&mut scene, Event::Key(Key::Escape));
    assert_eq!(scene.call_side(), None);
    open(&mut scene);
    send(&mut scene, Event::Move(20, 400));
    send(&mut scene, Event::Down);
    send(&mut scene, Event::Up);
    assert_eq!(scene.call_side(), None, "a press on the scrim");
    press(&mut scene, Button::Drawer);
    assert!(scene.rail_only());
    assert_eq!(scene.call_side(), None);
    // What is under way in the conversation does not hold the chat.
    scene.close_side();
    scene.social.home.drawer = false;
    scene.social.pending = true;
    open(&mut scene);
    press(&mut scene, Button::HideChat);
    assert_eq!(scene.call_side(), None);
    // Escape leaves a column where it is.
    let mut scene = call(1280, 800);
    press(&mut scene, Button::Chat);
    send(&mut scene, Event::Key(Key::Escape));
    assert!(scene.chat_open() && scene.stage_panel());
}

/// The conversation's room is the call's for as long as it lasts, from the
/// ringing on.
#[test]
fn a_private_call_has_its_room_until_it_ends() {
    let mut scene = dm_plain(1280, 800);
    let mut voice = fixture();
    voice.call("dm", "Maja Nowak", "maja", false);
    scene.voice = Some(voice);
    scene.settle_call_view();
    assert!(scene.stage_panel(), "while it rings");
    scene.voice_update(Update::Connected(1));
    send(&mut scene, Event::Key(Key::Escape));
    scene.leave_call_view();
    assert!(scene.stage_panel());
    scene.leave_voice();
    assert!(!scene.stage_shown() && at(&scene, &Button::Input).is_some());
}

/// Cinema gives a private call the header's room and what stands beside it.
/// A shared screen reaches the edges, and the small tiles step aside.
#[test]
fn cinema_gives_a_private_call_the_room() {
    let mut scene = call(1280, 800);
    press(&mut scene, Button::Chat);
    assert!(scene.chat_open());
    scene.media_action(Control::Cinema);
    let room = Rect::new(316, 0, 964, 800);
    assert_eq!(scene.stage_rect(), room);
    assert!(!scene.chat_open() && at(&scene, &Button::Chat).is_none());
    // What arrives now is not read.
    let before = unread(&scene);
    scene.incoming(arrival("a"));
    assert_eq!(unread(&scene), before + 1);
    scene.draw(&mut Surface::recorder(1280, 800));
    send(&mut scene, Event::Key(Key::Escape));
    assert!(!scene.cinema() && scene.stage_panel());
    assert!(scene.chat_open(), "the chat comes back");
}

/// The drawer comes and goes in the web's 140 ms and the window rests
/// before and after; a column stands at once.
#[test]
fn the_drawer_slides_and_a_column_does_not() {
    use stellarr_ui::motion::Reduce;
    let paint = |scene: &ChatScene, s: &mut Surface, at: u64| {
        s.frame(at, Reduce::Off);
        scene.draw_social(s, Pose::REST);
        // The times in the rail go on by the minute.
        s.next_frame().filter(|next| next - at < 60_000)
    };
    let mut scene = call(700, 800);
    let mut s = Surface::new(700, 800);
    assert_eq!(paint(&scene, &mut s, 1000), None);
    press(&mut scene, Button::Chat);
    assert_eq!(paint(&scene, &mut s, 1000), Some(1000));
    assert_eq!(paint(&scene, &mut s, 1070), Some(1070));
    assert_eq!(paint(&scene, &mut s, 1140), None);
    // Shut, nothing of it is in reach while it leaves.
    press(&mut scene, Button::HideChat);
    assert_eq!(scene.chat_rect(), None);
    assert!(at(&scene, &Button::Input).is_none());
    assert_eq!(paint(&scene, &mut s, 2000), Some(2000));
    assert_eq!(paint(&scene, &mut s, 2140), None);
    let mut scene = call(1280, 800);
    let mut s = Surface::new(1280, 800);
    // The dock comes in with the rail.
    paint(&scene, &mut s, 1000);
    assert_eq!(paint(&scene, &mut s, 1200), None);
    press(&mut scene, Button::Chat);
    // Only its button in the header changes, in 90 ms.
    send(&mut scene, Event::Leave);
    assert_eq!(paint(&scene, &mut s, 2000), Some(2000));
    assert_eq!(paint(&scene, &mut s, 2090), None);
}

/// The profile's drawer takes as long, leaves with the person on it, and
/// lies on the same scrim as the chat's.
#[test]
fn the_profile_slides_both_ways_and_shares_the_chats_scrim() {
    use stellarr_ui::motion::Reduce;
    let mut s = Surface::recorder(700, 800);
    // How strong the scrim is and whether anything stands on it.
    let mut draw = |scene: &ChatScene, now| {
        s.frame(now, Reduce::Off);
        s.reset();
        scene.draw_side_drawers(&mut s);
        let scrim = s.commands().first().map_or(0, |c| c.color.a);
        (scrim, s.commands().len() > 1)
    };
    let mut scene = dm_plain(700, 800);
    let full = scene.appearance.tones.scrim.a;
    assert_eq!(draw(&scene, 1000), (0, false));
    press(&mut scene, Button::Who);
    assert_eq!(draw(&scene, 2000), (0, false));
    let (half, person) = draw(&scene, 2070);
    assert!(half > 0 && half < full && person);
    assert_eq!(draw(&scene, 2140), (full, true));
    press(&mut scene, Button::HideProfile);
    assert!(at(&scene, &Button::HideProfile).is_none());
    assert_eq!(draw(&scene, 3000), (full, true));
    let (half, person) = draw(&scene, 3070);
    assert!(half > 0 && half < full && person);
    assert_eq!(draw(&scene, 3140), (0, false));
    // One gives its place to the other and the scrim stays.
    let mut scene = call(700, 800);
    press(&mut scene, Button::Chat);
    draw(&scene, 4000);
    scene.toggle_side(Side::Profile);
    assert!(scene.floating() && !scene.chat_drawer());
    for now in [4140, 4210, 4280] {
        assert_eq!(draw(&scene, now), (full, true));
    }
}

#[test]
fn crossing_the_breakpoint_hides_the_side_and_coming_back_shows_it() {
    let mut scene = call(1280, 800);
    press(&mut scene, Button::Chat);
    scene.resize(1000, 800);
    scene.settle_side();
    assert_eq!(scene.talk_place(), Place::Away);
    scene.resize(1100, 800);
    scene.settle_side();
    assert_eq!(scene.talk_place(), Place::Column);
}

#[test]
fn messages_wait_unread_until_the_chat_shows_them() {
    crate::language::sign_in(crate::language::Locale::En);
    let mut scene = call(1280, 800);
    scene.social.read_local("dm");
    assert_eq!(scene.incoming(arrival("a")), None);
    assert_eq!(scene.incoming(arrival("b")), None);
    assert_eq!(scene.incoming(arrival("b")), None, "the same one again");
    assert_eq!(unread(&scene), 2);
    assert_eq!(scene.chat_name(), "Chat, 2 unread");
    // Opening reads them, once.
    press(&mut scene, Button::Chat);
    assert_eq!(read_op(&mut scene).as_deref(), Some("dm"));
    assert_eq!((unread(&scene), scene.chat_name().as_str()), (0, "Chat"));
    scene.settle_side();
    assert_eq!(read_op(&mut scene), None);
    // While it is open they are read as they come.
    assert_eq!(scene.incoming(arrival("c")).as_deref(), Some("dm"));
    assert_eq!(unread(&scene), 0);
    // A fresh list says what it says while the chat is shut, and is read
    // like a message while it is open.
    let encryption = scene.social.current().unwrap().encryption.clone();
    let fresh = || {
        let mut list = state();
        list.conversations[0].encryption = encryption.clone();
        list.conversations[0].last_message = Some(arrival("c"));
        list.conversations[0].unread = 1;
        View::Sync(list)
    };
    assert_eq!(scene.social_result(fresh()).as_deref(), Some("dm"));
    assert_eq!(unread(&scene), 0);
    press(&mut scene, Button::Chat);
    assert_eq!(scene.social_result(fresh()), None);
    assert_eq!(unread(&scene), 1);
    press(&mut scene, Button::Chat);
    assert_eq!(read_op(&mut scene).as_deref(), Some("dm"));
    // The stage on the whole screen covers the chat: nothing in it is seen.
    scene.shell.stage_full = true;
    assert_eq!(scene.incoming(arrival("d")), None);
    assert_eq!(unread(&scene), 1);
    scene.shell.stage_full = false;
    scene.settle_side();
    assert_eq!(read_op(&mut scene).as_deref(), Some("dm"));
}

#[test]
fn a_reader_has_the_messages_of_a_call_while_its_chat_is_open() {
    use crate::accessibility::{Item, Snapshot};
    let read = |scene: &ChatScene| Snapshot::new(1., None, Some(scene));
    let asked = |words: Option<&str>| words.is_some_and(|w| w.contains("Jesteś?"));
    let shown = |tree: &Snapshot| tree.items.iter().any(|i| asked(i.node.value()));
    // The chat is a column, then a drawer.
    for w in [1280, 900] {
        let mut scene = call(w, 800);
        let before = read(&scene);
        scene.incoming(arrival("a"));
        for asking in [false, true] {
            scene.shell.share_warning = asking;
            let shut = read(&scene);
            assert!(!shown(&shut) && shut.news(&before).is_none(), "{w}");
        }
        scene.shell.share_warning = false;
        // The keyboard is on the call, and still the button has the press.
        scene.focus_stage(Control::MicToggle);
        let name = scene.chat_name();
        let named = |i: &Item| i.node.label() == Some(name.as_str());
        let button = read(&scene).items.into_iter().find(named).unwrap();
        assert!(button.focus(None, Some(&mut scene)));
        send(&mut scene, Event::Key(Key::Enter));
        assert!(scene.chat_open(), "{w}");
        let open = read(&scene);
        assert!(shown(&open), "{w}");
        scene.incoming(arrival("b"));
        assert!(asked(read(&scene).news(&open).as_deref()), "{w}");
    }
}

#[test]
fn a_conversation_opened_during_its_call_stays_unread_until_the_call_leaves_the_room() {
    let mut scene = call(1280, 800);
    let mut list = state();
    let off = scene.social.current().unwrap().encryption.clone();
    list.conversations[0].encryption = off;
    let read = View::Conversation(list, "dm".into(), page(false));
    assert_eq!(scene.social_result(read), None);
    assert_eq!(unread(&scene), 2);
    // An action already on its way is not lost to the mark; it goes after.
    scene.voice.as_mut().unwrap().select(None);
    scene.action = Some(Action::Browse);
    scene.settle_side();
    assert_eq!(scene.take_action(), Some(Action::Browse));
    assert_eq!(unread(&scene), 2);
    scene.settle_side();
    assert_eq!(read_op(&mut scene).as_deref(), Some("dm"));
}

#[test]
fn the_field_waits_for_a_press_before_it_takes_the_keyboard() {
    let mut scene = call(1280, 800);
    let typed = |scene: &ChatScene| scene.social.field.body.clone();
    send(&mut scene, Event::Text("a".into()));
    press(&mut scene, Button::Chat);
    send(&mut scene, Event::Text("b".into()));
    assert_eq!(typed(&scene), "", "opening the chat takes no keys");
    assert!(!scene.typing() && !scene.dm_pastes());
    press(&mut scene, Button::Input);
    send(&mut scene, Event::Text("Hej".into()));
    assert_eq!(typed(&scene), "Hej");
    assert!(scene.typing() && scene.dm_pastes());
    // Tab goes on to the buttons, and back to the field.
    send(&mut scene, Event::Tab { reverse: false });
    assert!(!scene.typing());
    send(&mut scene, Event::Tab { reverse: true });
    assert!(scene.typing());
    // A press on the call lets go of it, and the draft stays.
    scene.pointer = Some((500, 400));
    scene.leave_field();
    assert!(!scene.typing());
    press(&mut scene, Button::Chat);
    press(&mut scene, Button::Chat);
    assert_eq!(typed(&scene), "Hej");
}

#[test]
fn the_scrolling_keys_move_the_chat_beside_its_call() {
    for (w, place) in [(1280, Place::Column), (900, Place::Drawer)] {
        let mut scene = call(w, 800);
        for n in 0..80 {
            scene.incoming(arrival(&n.to_string()));
        }
        press(&mut scene, Button::Chat);
        assert!(scene.talk_place() == place && !scene.typing(), "{w}");
        let (at, end) = scene.talk_way();
        assert!(at == end && end > 0., "{w}");
        send(&mut scene, Event::Key(Key::PageUp));
        assert!(scene.talk_way().0 < end, "{w}");
        send(&mut scene, Event::Key(Key::End));
        assert_eq!(scene.talk_way().0, end, "{w}");
        // Shut, it leaves the keys alone.
        scene.close_side();
        assert!(!scene.talk_scroll_key(&Event::Key(Key::PageUp), 0), "{w}");
    }
}

#[test]
fn an_open_drawer_takes_the_keyboard_from_the_field_under_it() {
    for w in [420, 700] {
        let mut scene = dm_plain(w, 720);
        assert!(scene.typing() && scene.dm_pastes(), "{w}");
        press(&mut scene, Button::Who);
        assert!(scene.floating() && !scene.field_has_keys(), "{w}");
        assert!(!scene.typing() && !scene.dm_pastes(), "{w}");
        send(&mut scene, Event::Text("a".into()));
        press(&mut scene, Button::HideProfile);
        assert!(!scene.typing(), "{w}");
        press(&mut scene, Button::Input);
        send(&mut scene, Event::Text("b".into()));
        assert_eq!(scene.social.field.body, "b", "{w}");
    }
}

#[test]
fn the_row_beside_a_call_is_the_phones() {
    for w in [1280, 700] {
        let mut scene = call(w, 800);
        press(&mut scene, Button::Chat);
        let row = |scene: &ChatScene| {
            let (_, send, names, ..) = scene.dm_probe();
            (names, send.is_some())
        };
        assert_eq!(row(&scene), (vec!["emoji", "mic"], false), "{w}");
        // Its buttons stand 4 px apart, everywhere else 2.
        let (x, width) = scene.dm_area();
        let slots = scene.dm_row(x, width).slots;
        assert_eq!(slots[1].1.x - right(slots[0].1), 4, "{w}");
        press(&mut scene, Button::Input);
        send(&mut scene, Event::Text("Już idę".into()));
        assert_eq!(row(&scene), (vec!["emoji"], true), "{w}");
        send(&mut scene, Event::Key(Key::Enter));
        assert!(matches!(
            scene.take_action(),
            Some(Action::Social(Op::Send { text, .. })) if text == "Już idę"
        ));
    }
}

#[test]
fn the_emoji_grid_stands_on_the_field_inside_the_panel() {
    for w in [1280, 700] {
        let mut scene = call(w, 800);
        press(&mut scene, Button::Chat);
        let field = at(&scene, &Button::Input).unwrap();
        assert_eq!(field.y + field.height as i32, 788, "{w}");
        // On a phone the web's picker is a sheet over the field.
        let bottom = if w < 768 { 788 } else { field.y };
        press(&mut scene, Button::Emoji);
        assert!(matches!(
            scene.take_action(),
            Some(Action::Social(Op::Emoji))
        ));
        let panel = scene.chat_rect().unwrap();
        let grid = scene.field_emoji_place().rect;
        assert!(inside(panel, grid), "{w}");
        // The web's picker is 438 px high.
        let foot = grid.y + grid.height as i32;
        assert_eq!((grid.height, foot), (438, bottom), "{w}");
        // It goes with the chat and never stands over the call.
        scene.close_side();
        scene.social_result(View::NoEmoji);
        assert!(!scene.emoji.is_open(), "{w}");
    }
}

/// A right click on the newest message, one on the send button, the time
/// card and a row of files, in the panel's 296 px.
#[test]
fn menus_and_files_of_the_panel_stay_in_the_window() {
    crate::language::sign_in(crate::language::Locale::Pl);
    for w in [1280, 900, 360] {
        let mut scene = call(w, 800);
        press(&mut scene, Button::Chat);
        let window = Rect::new(0, 0, w, 800);
        let panel = scene.chat_rect().unwrap();
        scene.incoming(arrival("a"));
        let right_click = |scene: &mut ChatScene, x, y| {
            send(scene, Event::Move(x, y));
            send(scene, Event::Secondary);
        };
        let (x, y) = words_of(&scene, "a");
        right_click(&mut scene, x, y);
        assert!(scene.dm_menu_open(), "{w}: a message to copy");
        let (card, items) = scene.message_menu_nodes().unwrap();
        assert!(inside(window, card), "{w}: {card:?}");
        assert!(items.iter().any(|i| i.2 == web!("message.action.copyText")));
        send(&mut scene, Event::Key(Key::Escape));
        assert!(!scene.dm_menu_open() && scene.chat_open());
        press(&mut scene, Button::Input);
        send(&mut scene, Event::Text("Do jutra".into()));
        for n in 0..3 {
            send(&mut scene, Event::Drop(format!("zdjęcie-{n}.png").into()));
        }
        // Files stand in the panel, over the field, and come off again.
        let field = at(&scene, &Button::Input).unwrap();
        for n in 0..3 {
            let r = at(&scene, &Button::Chip(n, Part::Remove)).unwrap();
            assert!(inside(panel, r) && r.y + r.height as i32 <= field.y, "{w}");
        }
        press(&mut scene, Button::Chip(1, Part::Remove));
        assert_eq!(scene.social.files.len(), 2);
        // The send button's menu, and the time it opens on.
        let submit = at(&scene, &Button::Submit).unwrap();
        right_click(&mut scene, submit.x + 4, submit.y + 4);
        let menu = scene.dm_menu_layout().expect("send later");
        assert!(inside(window, menu.card), "{w}: {:?}", menu.card);
        send(&mut scene, Event::Key(Key::Up));
        send(&mut scene, Event::Key(Key::Enter));
        let when = scene.dm_when_card().expect("the time card").frame;
        assert!(inside(window, when), "{w}: {when:?}");
        send(&mut scene, Event::Key(Key::Escape));
        assert!(scene.dm_when_card().is_none() && scene.chat_open());
        assert!(scene.typing(), "the field has the keyboard back");
    }
}

/// The encrypted conversation, opened with its key, in its call.
fn sealed() -> ChatScene {
    let mut scene = dm_plain(1280, 800);
    scene.social_result(View::Conversation(state(), "dm".into(), page(false)));
    scene.take_action();
    scene.social_result(View::Unlocked("dm".into(), page(true)));
    scene.take_action();
    ring(&mut scene);
    scene
}

#[test]
fn an_encrypted_conversation_writes_sealed_beside_its_call() {
    let mut scene = sealed();
    press(&mut scene, Button::Chat);
    press(&mut scene, Button::Input);
    send(&mut scene, Event::Text("Zgoda".into()));
    send(&mut scene, Event::Drop("/tmp/zdjecie.jpg".into()));
    files::all_up(&mut scene);
    send(&mut scene, Event::Key(Key::Enter));
    assert!(matches!(
        scene.take_action(),
        Some(Action::Social(Op::Sealed { text, files, .. }))
            if text == "Zgoda" && files.len() == 1
    ));
}

#[test]
fn a_changed_code_locks_the_chat_in_its_panel() {
    let mut scene = sealed();
    // Shut, there is no field for a file or a word to land in.
    send(&mut scene, Event::Drop("/tmp/zdjecie.jpg".into()));
    assert!(scene.social.files.is_empty());
    press(&mut scene, Button::Chat);
    scene.social_result(View::Error(stellarr_client::encryption::CODE_CHANGED));
    scene.take_action();
    assert_eq!(at(&scene, &Button::Input), None);
    let (note, button) = scene.composer_off_layout().unwrap();
    let panel = scene.chat_rect().unwrap();
    assert!(inside(panel, note) && inside(note, button.unwrap()));
    // What arrives and cannot be opened is not read.
    let mut locked = arrival("x");
    locked.encrypted = Some(Default::default());
    assert_eq!(scene.incoming(locked), None);
}

#[test]
#[ignore = "writes the chat beside a call to STELLARR_PREVIEW_DIR"]
fn preview_the_chat_beside_a_call() {
    use crate::room_header::preview;
    crate::language::sign_in(crate::language::Locale::Pl);
    for light in [false, true] {
        for w in [1280, 900, 700, 360] {
            let mut scene = call(w, 800);
            let theme = stellarr_client::chat_ops::appearance::Theme {
                light,
                ..Default::default()
            };
            scene.receive_theme(Some(theme.clone()));
            let shot = |scene: &ChatScene, name: &str| {
                let mut s = Surface::new(w, 800);
                s.with_palette(scene.appearance.colors, |s| {
                    scene.draw_social(s, Pose::REST)
                });
                preview(&s, &format!("beside-{name}-{w}-{}", u8::from(light)));
            };
            scene.social.read_local("dm");
            for id in ["a", "b", "c"] {
                scene.incoming(arrival(id));
            }
            shot(&scene, "shut");
            press(&mut scene, Button::Chat);
            shot(&scene, "open");
            press(&mut scene, Button::Input);
            send(&mut scene, Event::Text("Już idę, daj mi chwilę".into()));
            shot(&scene, "typed");
            press(&mut scene, Button::Emoji);
            scene.take_action();
            shot(&scene, "emoji");
            send(&mut scene, Event::Key(Key::Escape));
            for n in 0..3 {
                send(&mut scene, Event::Drop(format!("zdjęcie-{n}.png").into()));
            }
            shot(&scene, "files");
            let r = at(&scene, &Button::Submit).unwrap();
            send(&mut scene, Event::Move(r.x + 4, r.y + 4));
            send(&mut scene, Event::Secondary);
            shot(&scene, "later");
            send(&mut scene, Event::Key(Key::Up));
            send(&mut scene, Event::Key(Key::Enter));
            shot(&scene, "when");
            // The ordinary room, whose grid stands on the row too.
            let mut scene = dm_plain(w, 800);
            scene.receive_theme(Some(theme));
            send(&mut scene, Event::Text("Raz\nDwa\nTrzy".into()));
            press(&mut scene, Button::Emoji);
            scene.take_action();
            shot(&scene, "room");
        }
    }
    for w in [900, 700] {
        use stellarr_ui::motion::Reduce;
        let mut scene = call(w, 800);
        let mut s = Surface::new(w, 800);
        for (at, name) in [
            (0, ""),
            (0, ""),
            (45, "in"),
            (200, ""),
            (200, ""),
            (245, "out"),
        ] {
            s.frame(1000 + at, Reduce::Off);
            s.with_palette(scene.appearance.colors, |s| {
                scene.draw_social(s, Pose::REST)
            });
            if !name.is_empty() {
                preview(&s, &format!("beside-slide-{name}-{w}-0"));
            } else if at == 0 && !scene.chat_open() {
                press(&mut scene, Button::Chat);
            } else if at == 200 && scene.chat_open() {
                press(&mut scene, Button::HideChat);
            }
        }
    }
    let mut scene = sealed();
    press(&mut scene, Button::Chat);
    scene.social_result(View::Error(stellarr_client::encryption::CODE_CHANGED));
    let mut s = Surface::new(1280, 800);
    s.with_palette(scene.appearance.colors, |s| {
        scene.draw_social(s, Pose::REST)
    });
    preview(&s, "beside-locked-1280-0");
}

#[test]
fn the_open_conversations_row_leads_back_while_an_answer_is_awaited() {
    // Your own activity fills the call's room, with the rail as a drawer.
    let mut scene = call(680, 760);
    let _rx = scene.run_own_activity("Orbita");
    scene.dm_drawer(true);
    assert!(!scene.stage_shown());
    scene.take_action();
    scene.social.pending = true;
    press(&mut scene, Button::Run(Op::Read("dm".into(), None)));
    assert!(scene.stage_shown() && !scene.social.home.drawer);
    assert!(scene.take_action().is_none(), "nothing more is asked");
}
