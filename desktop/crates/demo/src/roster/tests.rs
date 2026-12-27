use super::*;
#[test]
fn card_tracks_identity_on_reorder_and_closes_on_removal() {
    for w in [680, 1280, 1440] {
        let mut scene =
            ChatScene::connected(w, 700, "Klub".into(), "Ja".into(), vec!["ogólny".into()]);
        let a = demo_member("a".into(), "Ada".into(), true);
        let b = demo_member("b".into(), "Mira".into(), false);
        scene.roster_members(&[a.clone(), b.clone()]);
        if w < 1024 {
            scene.activate(Control::Roster);
        }
        let (_, r) = scene
            .controls()
            .into_iter()
            .find(|(c, _)| *c == Control::Person(0))
            .unwrap();
        for e in [Event::Move(r.x + 10, r.y + 15), Event::Down, Event::Up] {
            scene.event(e, 0);
        }
        assert!(scene.shell.card.is_some());
        scene.take_action();
        scene.roster_members(&[b.clone(), a.clone()]);
        scene.draw(&mut Surface::new(w, 700));
        scene.event(Event::Text("hej".into()), 0);
        scene.event(Event::Key(Key::Enter), 0);
        assert!(
            matches!(scene.take_action(),Some(Action::Social(stellarr_client::social::Op::Open(id))) if id=="a")
        );
        scene.social.open = false;
        scene.show_card(1);
        scene.roster_members(&[b]);
        assert!(scene.shell.card.is_none());
    }
}

pub(crate) const NAMES: [&str; 6] = [
    "Ada Nowak",
    "Emil Polak",
    "Mira Lis",
    "Norbert Rak",
    "Stefan Król",
    "Zofia Kot",
];

/// Six identities in server order. The voice fixture seats Mira, Norbert and
/// Stefan in the first room, so their IDs are their names.
pub(crate) fn people(w: u32, h: u32) -> ChatScene {
    let mut scene = ChatScene::connected(
        w,
        h,
        "Klub Nocny".into(),
        "Ada Nowak".into(),
        ["ogólny", "nocne-wypady"].map(String::from).to_vec(),
    );
    let members: Vec<_> = NAMES
        .into_iter()
        .enumerate()
        .map(|(i, name)| Member {
            id: name.into(),
            username: name.split(' ').next().unwrap().to_lowercase(),
            display_name: name.into(),
            presence: ["online", "idle", "dnd", "online", "offline", "offline"][i].into(),
            custom_status: (i == 1).then(|| "W górach".into()),
            ..Default::default()
        })
        .collect();
    scene.me_id(members[0].id.clone());
    scene.roster_members(&members);
    scene.voice = Some(stellarr_client::voice::fixture());
    if w < 1440 {
        scene.activate(Control::Roster);
    }
    scene.relayout();
    scene
}

#[test]
#[ignore = "CPU benchmark and optional STELLARR_PEOPLE_DIR snapshots"]
fn roster_capture() {
    use std::io::Write;
    for (w, h) in [(320, 700), (680, 680), (1280, 800), (1440, 900)] {
        let scene = people(w, h);
        if let Some(dir) = std::env::var_os("STELLARR_PEOPLE_DIR") {
            let save = |scene: &ChatScene, name: &str| {
                let mut s = Surface::new(w, h);
                scene.draw(&mut s);
                let path = std::path::Path::new(&dir).join(format!("{name}-{w}.ppm"));
                let mut f = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
                write!(f, "P6\n{w} {h}\n255\n").unwrap();
                for p in s.pixels().as_chunks::<4>().0 {
                    f.write_all(&p[..3]).unwrap()
                }
            };
            save(&scene, "roster");
            let mut menu = people(w, h);
            menu.voice.as_mut().unwrap().current = Some(0);
            menu.composer_permissions(vec!["moderateMembers".into(), "manageBans".into()]);
            menu.activate(Control::PersonMore(2));
            menu.event(Event::Key(Key::Down), 0);
            save(&menu, "menu");
        }
        let mut s = Surface::recorder(w, h);
        let mut times = vec![];
        for i in 0..110 {
            s.reset();
            let start = std::time::Instant::now();
            scene.paint_roster(&mut s);
            std::hint::black_box(s.commands());
            if i >= 10 {
                times.push(start.elapsed().as_nanos())
            }
        }
        times.sort_unstable();
        println!("roster {w} p50={} p95={} ns", times[49], times[94]);
    }
}

use MenuItem as I;
use stellarr_client::chat_ops::{Op, ResultView, admin::Request, moderation};
use stellarr_client::social::{Op as SocialOp, Request as Invite, State, User, View};
use stellarr_ui::motion::Reduce;

fn rect(s: &ChatScene, c: Control) -> Rect {
    s.controls().into_iter().find(|(k, _)| *k == c).unwrap().1
}
fn right_click(s: &mut ChatScene, c: Control) {
    let r = rect(s, c);
    s.event(Event::Move(r.x + 20, r.y + 20), 0);
    s.event(Event::Secondary, 0);
}
fn cursor(s: &ChatScene) -> Option<Slot> {
    s.shell.menu.as_ref().map(|m| m.cursor)
}
fn walk_to(s: &mut ChatScene, item: MenuItem) {
    for _ in 0..12 {
        if cursor(s) == Some(Slot::Item(item)) {
            return;
        }
        s.event(Event::Key(Key::Down), 0);
    }
    panic!("{item:?} is not offered");
}
fn moderator(s: &mut ChatScene) {
    s.composer_permissions(vec!["moderateMembers".into(), "manageBans".into()]);
}
const ROW: Origin = Origin::Row { more: false };

#[test]
fn seated_people_count_as_reachable_and_rows_show_name_only() {
    let scene = people(1440, 900);
    let mut titles = vec![];
    scene.roster_layout(|i, _, title, count| {
        if i.is_none() {
            titles.push((title.to_owned(), count))
        }
    });
    let online = (web!("presence.online").to_owned(), 5);
    assert_eq!(titles, [online, (web!("presence.offline").to_owned(), 1)]);
    let mut order = vec![];
    scene.roster_rows(|i, _| order.push(scene.shell.members[i].display_name.clone()));
    assert_eq!(order[4], "Stefan Król");
    assert_eq!(order[5], "Zofia Kot");
    let mut s = people(1440, 900);
    let reversed: Vec<_> = s.shell.members.iter().rev().cloned().collect();
    s.roster_members(&reversed);
    let mut order = vec![];
    s.roster_rows(|i, _| order.push(s.shell.members[i].display_name.as_str()));
    assert_eq!(
        order,
        [
            "Stefan Król",
            "Norbert Rak",
            "Mira Lis",
            "Emil Polak",
            "Ada Nowak",
            "Zofia Kot"
        ],
        "server order within each group, as on web"
    );
}

#[test]
fn narrow_drawer_takes_most_of_the_window_and_a_finger_gets_larger_buttons() {
    for (w, width, top) in [(320, 232, 56), (680, 408, 56), (1440, 264, 52)] {
        let mut s = people(w, 700);
        assert_eq!(s.geometry.roster.width, width);
        assert_eq!(s.roster_top(), top);
        for (coarse, size) in [(false, 32), (true, 44)] {
            s.pointer_coarse(coarse);
            let more = rect(&s, Control::PersonMore(1));
            assert_eq!((more.width, more.height), (size, size), "{w}");
            // The button that puts the list away keeps to its header.
            let away = s.roster_toggle();
            assert_eq!((away.width, away.height), (size, size));
            assert_eq!(away.y, (top - size as i32) / 2);
        }
    }
}

/// Measured on the web at the same sizes: the first group's caption and
/// rows, the second group under them, and the column of faces.
#[test]
fn the_list_stands_where_the_web_has_it() {
    let mut s = people(1440, 900);
    let row = rect(&s, Control::Person(1));
    assert_eq!((row.x, row.width, row.height), (1189, 240, 44));
    assert_eq!(rect(&s, Control::PersonMore(1)).x, row.x + 240 - 36);
    let mut at = vec![];
    s.roster_layout(|_, r, _, _| at.push(r.y));
    assert_eq!(at[..2], [64, 86]);
    // A list that scrolls keeps 8 px for its bar, and ends 16 px under its
    // last row.
    s.resize(1440, 200);
    assert_eq!(rect(&s, Control::Person(1)).width, 232);
    s.shell.roster_y = s.roster_limit();
    let mut end = 0;
    s.roster_layout(|_, r, _, _| end = r.y + r.height as i32);
    assert!((183..=184).contains(&end), "{end}");
    s.resize(1100, 800);
    s.show_roster(false);
    s.relayout();
    let face = rect(&s, Control::Person(1));
    assert_eq!((face.x, face.width, face.height), (1055, 32, 32));
    assert_eq!(rect(&s, Control::Roster), Rect::new(1055, 12, 32, 32));
    // The faces go down with a finger's larger button.
    s.pointer_coarse(true);
    assert_eq!(rect(&s, Control::Roster), Rect::new(1049, 12, 44, 44));
    assert_eq!(rect(&s, Control::Person(1)).y, face.y + 12);
}

#[test]
fn the_list_shows_how_far_it_is_scrolled_under_the_pointer() {
    let mut s = people(1440, 200);
    // The middle of the bar at its top, where the list stands unscrolled.
    let ink = |s: &ChatScene| {
        let mut window = Surface::new(1440, 200);
        s.draw(&mut window);
        let at = (70 * 1440 + 1436) * 4;
        window.pixels()[at..at + 3].to_vec()
    };
    let bare = ink(&s);
    // Over the caption, which is no control of its own.
    assert!(s.event(Event::Move(1200, 70), 0));
    assert_ne!(ink(&s), bare);
    assert!(s.event(Event::Leave, 0));
    assert_eq!(ink(&s), bare);
}

#[test]
fn menu_offers_one_friendship_item_in_web_order() {
    let mut s = people(1440, 900);
    let emil = "Emil Polak";
    assert_eq!(
        s.menu_entries(emil, ROW),
        [
            Some(I::Profile),
            Some(I::Message),
            None,
            Some(I::AddFriend),
            Some(I::Block)
        ]
    );
    let user = User {
        id: emil.into(),
        ..Default::default()
    };
    s.social.list.requests.push(Invite {
        id: "r".into(),
        direction: "outgoing".into(),
        user: user.clone(),
        sent_at: None,
    });
    assert_eq!(
        s.menu_entries(emil, ROW),
        [Some(I::Profile), Some(I::Message), Some(I::Block)]
    );
    s.social.list.requests.clear();
    s.social.list.blocked.push(user);
    assert_eq!(
        s.menu_entries(emil, ROW),
        [Some(I::Profile), Some(I::Message), None, Some(I::Unblock)]
    );
    assert_eq!(
        s.menu_entries(emil, Origin::Seat),
        [Some(I::Profile), Some(I::Message)]
    );
    assert_eq!(s.menu_entries("Ada Nowak", ROW), [Some(I::Profile)]);
    s.set_developer_mode(true);
    assert_eq!(
        s.menu_entries("Ada Nowak", ROW),
        [Some(I::Profile), None, Some(I::CopyId)]
    );
}

#[test]
fn ordinary_members_get_no_moderation_and_staff_get_it_last() {
    let mut s = people(1440, 900);
    for id in NAMES {
        let items = s.menu_entries(id, ROW);
        assert!(
            !items
                .iter()
                .flatten()
                .any(|i| matches!(i, I::KickChannel | I::Kick | I::Ban)),
            "{id}"
        );
    }
    moderator(&mut s);
    assert_eq!(
        s.menu_entries("Mira Lis", Origin::Seat),
        [
            Some(I::Profile),
            Some(I::Message),
            None,
            Some(I::KickChannel),
            Some(I::Kick),
            Some(I::Ban)
        ]
    );
    assert_eq!(
        s.menu_entries("Emil Polak", ROW),
        [
            Some(I::Profile),
            Some(I::Message),
            None,
            Some(I::AddFriend),
            Some(I::Block),
            None,
            Some(I::Kick),
            Some(I::Ban)
        ]
    );
    s.composer_permissions(vec!["manageBans".into()]);
    assert_eq!(
        s.menu_entries("Emil Polak", Origin::Author),
        [Some(I::Profile), Some(I::Message), Some(I::Ban)]
    );
    assert_eq!(s.menu_entries("Ada Nowak", ROW), [Some(I::Profile)]);
}

#[test]
fn right_click_and_menu_key_walk_wrap_and_return_focus() {
    for w in [680, 1280, 1440] {
        let mut s = people(w, 800);
        right_click(&mut s, Control::Person(1));
        assert!(s.menu_for("Emil Polak"), "{w}");
        assert_eq!(cursor(&s), Some(Slot::Item(I::Profile)));
        s.event(Event::Key(Key::Up), 0);
        assert_eq!(cursor(&s), Some(Slot::Item(I::Block)));
        s.event(Event::Key(Key::Down), 0);
        s.event(Event::Key(Key::Down), 0);
        assert_eq!(cursor(&s), Some(Slot::Item(I::Message)));
        s.event(Event::Key(Key::Escape), 0);
        assert!(s.shell.menu.is_none());
        assert_eq!(s.focus.focused, Some(Control::Person(1)));
        assert!(s.take_action().is_none());
        s.event(Event::Key(Key::Menu), 0);
        assert!(s.menu_for("Emil Polak"));
        s.event(Event::Key(Key::Enter), 0);
        assert!(s.shell.menu.is_none());
        assert_eq!(
            s.shell.card.as_ref().map(|c| c.id.as_str()),
            Some("Emil Polak")
        );
    }
}

#[test]
fn dots_button_raises_the_menu_and_message_opens_the_conversation() {
    let mut s = people(1440, 900);
    s.activate(Control::PersonMore(1));
    assert!(s.menu_for("Emil Polak"));
    walk_to(&mut s, I::Message);
    s.event(Event::Key(Key::Enter), 0);
    assert_eq!(
        s.take_action(),
        Some(Action::Social(SocialOp::Open("Emil Polak".into())))
    );
    assert!(s.social.open);
}

#[test]
fn avatar_column_and_demo_offer_no_menu() {
    let mut s = people(1280, 800);
    s.activate(Control::Roster);
    assert_eq!(s.geometry.roster.width, 60);
    right_click(&mut s, Control::Person(1));
    assert!(s.shell.menu.is_none());
    let mut demo = ChatScene::new(1440, 900, 4);
    if demo
        .controls()
        .iter()
        .any(|(c, _)| *c == Control::Person(1))
    {
        right_click(&mut demo, Control::Person(1));
    }
    demo.event(Event::Key(Key::Menu), 0);
    assert!(demo.shell.menu.is_none());
}

#[test]
fn stale_target_or_withdrawn_right_never_acts() {
    let mut s = people(1440, 900);
    moderator(&mut s);
    right_click(&mut s, Control::Person(1));
    walk_to(&mut s, I::Kick);
    s.composer_permissions(vec![]);
    s.event(Event::Key(Key::Enter), 0);
    assert!(s.take_action().is_none());
    assert!(!s.tools.is_open());
    moderator(&mut s);
    right_click(&mut s, Control::Person(1));
    let rest: Vec<_> = s
        .shell
        .members
        .iter()
        .filter(|m| m.id != "Emil Polak")
        .cloned()
        .collect();
    s.roster_members(&rest);
    assert!(s.shell.menu.is_none());
}

/// The menu has the keyboard when the talk key comes up, and the call hears it.
#[test]
fn a_menu_opened_while_talking_lets_go_of_the_talk_key() {
    use stellarr_client::voice::Update;
    let mut s = people(1440, 900);
    let v = s.voice.as_mut().unwrap();
    v.select(Some(0));
    v.update(Update::Connected(1));
    v.toggle_talk_mode();
    let held = |s: &ChatScene| s.voice.as_ref().unwrap().held;
    s.event(Event::Key(Key::Talk(true)), 0);
    assert!(held(&s));
    assert!(s.member_menu("Emil Polak", ROW, rect(&s, Control::Person(1))));
    s.event(Event::Key(Key::Talk(false)), 0);
    assert!(!held(&s) && s.menu_here());
}

#[test]
fn kick_asks_first_and_rechecks_the_member_when_confirmed() {
    let mut s = people(1440, 900);
    moderator(&mut s);
    right_click(&mut s, Control::Person(1));
    walk_to(&mut s, I::Kick);
    s.event(Event::Key(Key::Enter), 0);
    assert!(s.tools.is_open());
    s.event(Event::Key(Key::Enter), 0);
    assert!(s.take_action().is_none(), "Cancel is the default");
    let kick = |s: &mut ChatScene| {
        s.member_menu("Emil Polak", ROW, rect(s, Control::Person(1)));
        walk_to(s, I::Kick);
        s.event(Event::Key(Key::Enter), 0);
        crate::accessibility::read_to_end(s);
        s.event(Event::Key(Key::Enter), 0);
    };
    kick(&mut s);
    assert_eq!(
        s.take_action(),
        Some(Action::Chat(
            0,
            Op::Moderate(moderation::Task::Kick("Emil Polak".into()))
        ))
    );
    s.chat_result(0, ResultView::Moderated(moderation::View::Done));
    assert!(!s.tools.is_open());
    s.member_menu("Emil Polak", ROW, rect(&s, Control::Person(1)));
    walk_to(&mut s, I::Kick);
    s.event(Event::Key(Key::Enter), 0);
    let members = s.shell.members.clone();
    s.roster_members(&members[..1]);
    crate::accessibility::read_to_end(&mut s);
    s.event(Event::Key(Key::Enter), 0);
    assert!(s.take_action().is_none());
    assert!(s.tools.is_open());
}

#[test]
fn ban_carries_its_reason_and_channel_kick_names_the_seat() {
    let mut s = people(1440, 900);
    moderator(&mut s);
    s.member_menu("Mira Lis", ROW, rect(&s, Control::Person(2)));
    walk_to(&mut s, I::Ban);
    s.event(Event::Key(Key::Enter), 0);
    s.event(Event::Key(Key::Escape), 0);
    assert!(s.take_action().is_none() && !s.tools.is_open());
    s.member_menu("Mira Lis", ROW, rect(&s, Control::Person(2)));
    walk_to(&mut s, I::Ban);
    s.event(Event::Key(Key::Enter), 0);
    s.event(Event::Text("  spam ".into()), 0);
    s.event(Event::Key(Key::Enter), 0);
    assert_eq!(
        s.take_action(),
        Some(Action::Chat(
            0,
            Op::Moderate(moderation::Task::Ban("Mira Lis".into(), "spam".into()))
        ))
    );
    s.chat_result(0, ResultView::Error("Brak uprawnień."));
    assert!(s.tools.is_open(), "a refusal stays on the card");
    s.tools = Default::default();
    s.member_menu("Mira Lis", Origin::Seat, rect(&s, Control::Person(2)));
    walk_to(&mut s, I::KickChannel);
    s.event(Event::Key(Key::Enter), 0);
    crate::accessibility::read_to_end(&mut s);
    s.event(Event::Key(Key::Enter), 0);
    let Some(Action::Chat(_, Op::Admin(Request::VoiceMembers(Some(change))))) = s.take_action()
    else {
        panic!("no channel kick")
    };
    assert_eq!(
        (change.from.id.as_str(), change.member.user_id.as_str()),
        ("Przy ognisku", "Mira Lis")
    );
    assert!(change.to.is_none());
}

#[test]
fn friendship_changes_stay_out_of_the_conversations_panel() {
    let mut s = people(1440, 900);
    right_click(&mut s, Control::Person(1));
    walk_to(&mut s, I::Block);
    s.event(Event::Key(Key::Enter), 0);
    assert!(s.take_action().is_none());
    crate::accessibility::read_to_end(&mut s);
    s.event(Event::Key(Key::Enter), 0);
    assert_eq!(
        s.take_action(),
        Some(Action::Social(SocialOp::Block("Emil Polak".into())))
    );
    assert!(!s.social.open && !s.tools.is_open());
    s.social_result(View::List(State {
        blocked: vec![User {
            id: "Emil Polak".into(),
            ..Default::default()
        }],
        ..Default::default()
    }));
    assert_eq!(
        s.menu_entries("Emil Polak", ROW),
        [Some(I::Profile), Some(I::Message), None, Some(I::Unblock)]
    );
    right_click(&mut s, Control::Person(1));
    walk_to(&mut s, I::Unblock);
    s.event(Event::Key(Key::Enter), 0);
    assert_eq!(
        s.take_action(),
        Some(Action::Social(SocialOp::Unblock("Emil Polak".into())))
    );
    s.social_result(View::Error("Nie udało się."));
    assert!(s.shell.relation.is_none());
    right_click(&mut s, Control::Person(1));
    walk_to(&mut s, I::Message);
    s.event(Event::Key(Key::Enter), 0);
    assert!(s.take_action().is_none() && !s.social.open);
    assert_eq!(
        s.live.as_ref().unwrap().notice,
        "Odblokuj tę osobę, żeby do niej napisać."
    );
    assert_eq!(s.focus.focused, Some(Control::Person(1)));
    right_click(&mut s, Control::Person(3));
    walk_to(&mut s, I::AddFriend);
    s.event(Event::Key(Key::Enter), 0);
    assert_eq!(
        s.take_action(),
        Some(Action::Social(SocialOp::Invite("norbert".into())))
    );
    assert!(!s.social.open);
}

#[test]
fn volume_strip_adjusts_people_in_my_call_without_closing() {
    let mut s = people(1440, 900);
    s.voice.as_mut().unwrap().current = Some(0);
    right_click(&mut s, Control::Person(2));
    assert_eq!(cursor(&s), Some(Slot::Volume));
    s.event(Event::Key(Key::Right), 0);
    assert_eq!(s.menu_volume("Mira Lis"), Some(105));
    s.event(Event::Key(Key::Left), 0);
    s.event(Event::Key(Key::Left), 0);
    assert_eq!(s.menu_volume("Mira Lis"), Some(95));
    assert!(s.menu_for("Mira Lis"));
    s.event(Event::Key(Key::Down), 0);
    assert_eq!(cursor(&s), Some(Slot::Gate));
    s.event(Event::Key(Key::Down), 0);
    assert_eq!(cursor(&s), Some(Slot::Suppression));
    s.event(Event::Key(Key::Down), 0);
    assert_eq!(cursor(&s), Some(Slot::Item(I::Profile)));
    s.event(Event::Key(Key::Escape), 0);
    assert_eq!(s.menu_volume("Emil Polak"), None);
    assert_eq!(s.menu_volume("Ada Nowak"), None);
}

#[test]
fn menu_rings_what_the_keyboard_is_on_and_slides_its_switches() {
    let mut s = people(1440, 900);
    s.voice.as_mut().unwrap().current = Some(0);
    right_click(&mut s, Control::Person(2));
    let l = s.menu_layout(s.shell.menu.as_ref().unwrap()).unwrap();
    let mut window = Surface::new(1440, 900);
    let mut paint = |s: &ChatScene, now, x: i32, y: i32| {
        window.frame(now, Reduce::Off);
        s.paint_menu(&mut window);
        let at = (y as usize * 1440 + x as usize) * 4;
        let pixel: [u8; 3] = window.pixels()[at..at + 3].try_into().unwrap();
        (pixel, window.next_frame())
    };
    let row = |item| {
        let (r, _) = l
            .rows
            .iter()
            .find(|(_, s)| *s == Some(Slot::Item(item)))
            .unwrap();
        (r.x + 4, r.y + r.height as i32 / 2)
    };
    let (first, last) = (row(I::Profile), row(I::Block));
    // The volume takes the keys, and the first action is lit beside it.
    assert_eq!(cursor(&s), Some(Slot::Volume));
    paint(&s, 0, 0, 0);
    let (lit, still) = paint(&s, 1000, first.0, first.1);
    assert_eq!(still, None);
    assert_ne!(lit, paint(&s, 1000, last.0, last.1).0);
    // Its ring waits for a key: a right click opened the menu.
    let t = l.track.unwrap();
    let bare = paint(&s, 1000, t.x - 3, t.y + 4).0;
    s.event(Event::Key(Key::Right), 0);
    assert_ne!(paint(&s, 1000, t.x - 3, t.y + 4).0, bare);
    // A switch flipped in place slides its knob, once.
    s.event(Event::Key(Key::Down), 0);
    assert_eq!(paint(&s, 2000, 0, 0).1, None);
    s.event(Event::Key(Key::Enter), 0);
    assert_eq!(paint(&s, 3000, 0, 0).1, Some(3000));
    assert_eq!(paint(&s, 3140, 0, 0).1, None);
}

#[test]
fn gate_and_suppression_switch_in_place_for_people_in_my_call() {
    let mut s = people(1440, 900);
    s.voice.as_mut().unwrap().current = Some(0);
    right_click(&mut s, Control::Person(2));
    let on = |s: &ChatScene| {
        let v = s.voice.as_ref().unwrap();
        (v.gated("Mira Lis"), v.suppressed("Mira Lis"))
    };
    // From the keyboard: Enter and Space flip the switch under the cursor
    // and leave the menu open.
    s.event(Event::Key(Key::Down), 0);
    s.event(Event::Key(Key::Enter), 0);
    assert_eq!(on(&s), (true, false));
    s.event(Event::Key(Key::Down), 0);
    s.event(Event::Text(" ".into()), 0);
    assert_eq!(on(&s), (true, true));
    assert!(s.menu_for("Mira Lis") && s.take_action().is_none());
    // The switches sit under the volume, each below its rule, at the end of
    // their row; the label does not flip them, the switch does.
    let l = s.menu_layout(s.shell.menu.as_ref().unwrap()).unwrap();
    let row = |slot| l.rows.iter().find(|(_, s)| *s == Some(slot)).unwrap().0;
    let (volume, gate, suppression) = (row(Slot::Volume), row(Slot::Gate), row(Slot::Suppression));
    assert_eq!(gate.y, volume.y + volume.height as i32);
    assert_eq!(suppression.y, gate.y + 43);
    let first = l
        .rows
        .iter()
        .find(|(_, s)| matches!(s, Some(Slot::Item(_))))
        .unwrap()
        .0;
    assert_eq!(first.y, suppression.y + 43 + 8 + 11);
    let click = |s: &mut ChatScene, x: i32, y: i32| {
        for e in [Event::Move(x, y), Event::Down, Event::Up] {
            s.event(e, 0);
        }
    };
    click(&mut s, gate.x + 40, gate.y + 25);
    assert_eq!(on(&s), (true, true));
    let end = gate.x + gate.width as i32 - 9 - 22;
    click(&mut s, end, gate.y + 17 + 13);
    assert_eq!(on(&s), (false, true));
    assert_eq!(cursor(&s), Some(Slot::Gate));
    // With a mouse, a press just above the track misses it.
    click(&mut s, end, suppression.y + 9);
    assert_eq!(on(&s), (false, true));
    click(&mut s, end, suppression.y + 17 + 13);
    assert_eq!(on(&s), (false, false));
    assert_eq!(cursor(&s), Some(Slot::Suppression));
    // On a touch screen it also takes presses 9 px above and below the
    // track, as the web's switch does.
    s.shell.coarse = true;
    let l = s.menu_layout(s.shell.menu.as_ref().unwrap()).unwrap();
    let suppression = l
        .rows
        .iter()
        .find(|(_, s)| *s == Some(Slot::Suppression))
        .unwrap()
        .0;
    let end = suppression.x + suppression.width as i32 - 9 - 22;
    click(&mut s, end, suppression.y + 9);
    assert_eq!(on(&s), (false, true));
    click(&mut s, end, suppression.y + 17 + 26 + 8);
    assert_eq!(on(&s), (false, false));
    assert!(s.menu_for("Mira Lis"));
    // Nobody outside the call has them.
    s.event(Event::Key(Key::Escape), 0);
    right_click(&mut s, Control::Person(1));
    let slots = s.menu_slots("Emil Polak", s.shell.menu.as_ref().unwrap().origin);
    assert!(!slots.contains(&Slot::Gate) && !slots.contains(&Slot::Suppression));
}

#[test]
fn developer_mode_copies_the_id() {
    let mut s = people(1440, 900);
    s.set_developer_mode(true);
    right_click(&mut s, Control::Person(1));
    walk_to(&mut s, I::CopyId);
    s.event(Event::Key(Key::Enter), 0);
    assert_eq!(s.take_action(), Some(Action::Copy("Emil Polak".into())));
    assert_eq!(s.focus.focused, Some(Control::Person(1)));
}

#[test]
fn pointer_picks_items_and_a_press_outside_closes() {
    let mut s = people(1440, 900);
    right_click(&mut s, Control::Person(1));
    let l = s.menu_layout(s.shell.menu.as_ref().unwrap()).unwrap();
    assert!(l.rect.x + l.rect.width as i32 <= 1440 - 8);
    let (r, _) = l
        .rows
        .iter()
        .find(|(_, slot)| *slot == Some(Slot::Item(I::AddFriend)))
        .unwrap();
    s.event(Event::Move(r.x + 4, r.y + 4), 0);
    assert_eq!(s.cursor(), Cursor::Pointer);
    for e in [Event::Down, Event::Up] {
        s.event(e, 0);
    }
    assert_eq!(
        s.take_action(),
        Some(Action::Social(SocialOp::Invite("emil".into())))
    );
    right_click(&mut s, Control::Person(1));
    s.event(Event::Move(400, 400), 0);
    assert_eq!(s.cursor(), Cursor::Default);
    s.event(Event::Down, 0);
    assert!(s.shell.menu.is_none());
    s.event(Event::Up, 0);
    assert!(s.take_action().is_none());
}

#[test]
fn message_authors_raise_the_generic_menu() {
    let mut s = people(1440, 900);
    let rows: Vec<_> = ["Emil Polak", "Mira Lis"]
        .into_iter()
        .enumerate()
        .map(|(i, name)| {
            let mut m = stellarr_client::Message {
                id: format!("m{i}"),
                channel_id: "a".into(),
                content: "Cześć".into(),
                created_at: format!("2026-12-19 18:4{i}"),
                ..Default::default()
            };
            m.author.id = name.into();
            m.author.display_name = name.into();
            std::sync::Arc::new(m)
        })
        .collect();
    s.snapshot(
        0,
        rows.iter().map(|m| crate::Message {
            raw: Some(m),
            id: &m.id,
            name: &m.author.display_name,
            author_id: &m.author.id,
            own: false,
            edited: false,
            likes: 0,
            liked: false,
            reply: None,
            content: &m.content,
            created_at: &m.created_at,
        }),
        false,
    );
    let x = s.geometry.viewport.x + s.geometry.padding() + 20;
    let y = s.row_y(0) + s.room().messages[0].face_top(s.appearance.style) as i32 + 16;
    s.event(Event::Move(x, y), 0);
    s.event(Event::Secondary, 0);
    let menu = s.shell.menu.as_ref().expect("author menu");
    assert_eq!(
        (menu.id.as_str(), menu.origin),
        ("Emil Polak", Origin::Author)
    );
    s.event(Event::Key(Key::Escape), 0);
    assert!(s.shell.menu.is_none());
}

/// Puts both voice rooms of the voice fixture into the rail.
fn rail(s: &mut ChatScene) {
    use stellarr_client::chat_ops::admin::{self, order::Layout};
    let rooms = [
        ("ogólny", "text"),
        ("Przy ognisku", "voice"),
        ("nocne-wypady", "text"),
        ("Planowanie", "voice"),
    ]
    .map(|(name, kind)| admin::Room {
        id: name.into(),
        kind: kind.into(),
        name: name.into(),
        section_id: Some("a".into()),
        topic: String::new(),
        user_limit: 1,
    });
    let sections = [admin::access::Section {
        id: "a".into(),
        name: "a".into(),
    }];
    s.navigation(
        std::sync::Arc::new(Layout {
            rooms: rooms.to_vec(),
            sections: sections.to_vec(),
        }),
        &["ogólny".into(), "nocne-wypady".into()],
    );
}

#[test]
fn rail_participants_open_the_menu_for_everyone() {
    let mut s = people(1440, 900);
    rail(&mut s);
    // Every seat is a rail row of its own, whether or not it can be moved.
    let seat = rect(&s, Control::Occupant(0, 1));
    let room = rect(&s, Control::Voice(0));
    assert_eq!((seat.x, seat.y), (room.x + 28, room.y + 34 + 30));
    s.event(Event::Move(room.x + 60, room.y + 34 + 30 + 10), 0);
    s.event(Event::Secondary, 0);
    let menu = s.shell.menu.as_ref().expect("seat menu");
    assert_eq!(
        (menu.id.as_str(), menu.origin),
        ("Norbert Rak", Origin::Seat)
    );
    s.event(Event::Key(Key::Escape), 0);
    assert_eq!(s.focus.focused, Some(Control::Occupant(0, 1)));
    assert!(
        s.drag_hint().is_none(),
        "a seat you cannot move offers no drag"
    );
    s.event(Event::Key(Key::Menu), 0);
    assert!(
        s.menu_for("Norbert Rak"),
        "the menu key opens it on a focused seat"
    );
}

#[test]
fn seats_open_the_menu_before_the_server_layout_arrives() {
    // No `rail()` here: the server's channel layout has not arrived.
    let mut s = people(1440, 900);
    right_click(&mut s, Control::Occupant(0, 1));
    let menu = s.shell.menu.as_ref().expect("seat menu");
    assert_eq!(
        (menu.id.as_str(), menu.origin),
        ("Norbert Rak", Origin::Seat)
    );
}

#[test]
fn moderators_reach_seats_by_pointer_and_menu_key() {
    let mut s = people(1440, 900);
    moderator(&mut s);
    rail(&mut s);
    right_click(&mut s, Control::Occupant(0, 0));
    let menu = s.shell.menu.as_ref().expect("seat menu");
    assert_eq!((menu.id.as_str(), menu.origin), ("Mira Lis", Origin::Seat));
    s.event(Event::Key(Key::Escape), 0);
    assert_eq!(s.focus.focused, Some(Control::Occupant(0, 0)));
    s.focus.focused = Some(Control::Occupant(0, 1));
    s.event(Event::Key(Key::Menu), 0);
    assert!(s.menu_for("Norbert Rak"));
    walk_to(&mut s, I::KickChannel);
    s.event(Event::Key(Key::Enter), 0);
    crate::accessibility::read_to_end(&mut s);
    s.event(Event::Key(Key::Enter), 0);
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(_, Op::Admin(Request::VoiceMembers(Some(change)))))
            if change.member.user_id == "Norbert Rak" && change.to.is_none()
    ));
}

#[test]
fn menu_keys_jump_wrap_slide_and_scroll_blur_or_resize_close() {
    let mut s = people(1440, 900);
    s.voice.as_mut().unwrap().current = Some(0);
    right_click(&mut s, Control::Person(2));
    s.event(Event::Key(Key::End), 0);
    assert_eq!(cursor(&s), Some(Slot::Item(I::Block)));
    // Tab leaves the menu as it is.
    s.event(Event::Tab { reverse: false }, 0);
    assert_eq!(cursor(&s), Some(Slot::Item(I::Block)));
    s.event(Event::Key(Key::Home), 0);
    assert_eq!(cursor(&s), Some(Slot::Volume));
    let t = s
        .menu_layout(s.shell.menu.as_ref().unwrap())
        .unwrap()
        .track
        .unwrap();
    let mid = t.y + t.height as i32 / 2;
    s.event(Event::Move(t.x, mid), 0);
    s.event(Event::Down, 0);
    assert_eq!(s.menu_volume("Mira Lis"), Some(0));
    s.event(Event::Move(t.x + t.width as i32 / 2, mid), 0);
    assert_eq!(s.menu_volume("Mira Lis"), Some(100));
    s.event(Event::Move(t.x + t.width as i32 + 40, mid), 0);
    s.event(Event::Up, 0);
    assert_eq!(s.menu_volume("Mira Lis"), Some(200));
    assert!(s.menu_for("Mira Lis") && s.take_action().is_none());
    for _ in 0..3 {
        s.event(Event::Key(Key::Down), 0);
    }
    s.event(Event::Text(" ".into()), 0);
    assert!(s.shell.menu.is_none());
    assert_eq!(
        s.shell.card.as_ref().map(|c| c.id.as_str()),
        Some("Mira Lis")
    );
    for close in [Event::Scroll(1), Event::Blur] {
        let mut s = people(1440, 900);
        right_click(&mut s, Control::Person(1));
        s.event(close, 0);
        assert!(s.shell.menu.is_none());
    }
    let mut s = people(1440, 900);
    right_click(&mut s, Control::Person(1));
    s.resize(1280, 800);
    assert!(s.shell.menu.is_none());
}

#[test]
fn menu_stays_inside_small_windows_and_scrolls_to_its_cursor() {
    for (w, h) in [(320, 700), (680, 680), (320, 220), (1440, 300)] {
        let mut s = people(w, h);
        s.voice.as_mut().unwrap().current = Some(0);
        moderator(&mut s);
        s.activate(Control::PersonMore(2));
        assert!(s.menu_for("Mira Lis"), "{w}x{h}");
        for _ in 0..9 {
            let l = s.menu_layout(s.shell.menu.as_ref().unwrap()).unwrap();
            let window = Rect::new(0, 0, w, h);
            assert_eq!(l.rect.intersection(window), Some(l.rect), "{w}x{h}");
            let (r, _) = l.rows.iter().find(|(_, slot)| *slot == cursor(&s)).unwrap();
            assert_eq!(r.intersection(l.rect), Some(*r), "{w}x{h}");
            s.event(Event::Key(Key::Down), 0);
        }
    }
}

#[test]
fn presence_reads_in_the_webs_words_for_others_and_for_yourself() {
    let mut away = demo_member("a".into(), "Ada".into(), false);
    assert_eq!(state(&away), web!("presence.offline"));
    assert_eq!(own_state(&away), web!("account.presence.offlineLabel"));
    away.presence = "invisible".into();
    assert_eq!(state(&away), web!("presence.offline"));
    assert_eq!(own_state(&away), web!("account.presence.offlineLabel"));
    let here = demo_member("b".into(), "Mira".into(), true);
    assert_eq!(state(&here), web!("presence.online"));
    assert_eq!(own_state(&here), web!("account.presence.onlineLabel"));
}

#[test]
fn only_people_who_are_away_are_drawn_at_sixty_percent() {
    let s = people(1440, 900);
    let mut list = Surface::recorder(1440, 900);
    s.draw(&mut list);
    let faded: Vec<_> = list.layers().iter().filter(|l| l.opacity < 1.).collect();
    let [layer] = faded[..] else {
        panic!("one group for all of them: {faded:?}")
    };
    assert_eq!(layer.opacity, 0.6);
    // Stefan is offline, yet sits in a call: only Zofia is away.
    let (seated, away) = (rect(&s, Control::Person(4)), rect(&s, Control::Person(5)));
    assert!(layer.area.intersection(away).is_some());
    assert!(layer.area.intersection(seated).is_none());
}

/// Measured on the web at 150 %, where the line beside the list is one device
/// pixel and a caption 21.6 px tall: no logical pixel says where a face is.
#[test]
fn faces_stand_on_the_browsers_device_pixels() {
    // The first column and row of pixels a face is drawn on.
    let corner = |scene: &ChatScene, s: &Surface, i: usize| {
        let mut at = None;
        scene.roster_rows(|j, r| at = at.or((j == i).then_some(r)));
        let mut r = at.unwrap();
        if r.width > 32 {
            r = Rect::new(r.x + 8, r.y + 6, 32, 32);
        }
        let d = s.device(Rect::new(r.x - 3, r.y - 3, 36, 36));
        let pixels = s.pixels().as_chunks::<4>().0;
        let pixel = |x: i32, y: i32| pixels[(y * s.device_width() as i32 + x) as usize];
        let hit = |x, y| pixel(x, y) != pixel(d.x, d.y);
        let (xs, ys) = (d.x..d.x + d.width as i32, d.y..d.y + d.height as i32);
        (
            xs.clone().find(|&x| ys.clone().any(|y| hit(x, y))).unwrap(),
            ys.clone().find(|&y| xs.clone().any(|x| hit(x, y))).unwrap(),
        )
    };
    // The same of the first person's dot, without its keyline.
    let dot = |scene: &ChatScene, s: &Surface| {
        let mut at = None;
        scene.roster_rows(|_, r| at = at.or(Some(r)));
        let (r, tone) = (at.unwrap(), scene.appearance.tones.presence_online);
        let (x, y) = if r.width > 32 { (8, 6) } else { (0, 0) };
        let d = s.device(Rect::new(r.x + x + 25, r.y + y + 25, 10, 10));
        let pixels = s.pixels().as_chunks::<4>().0;
        let green = |x: i32, y: i32| {
            let [r, g, b, _] = pixels[(y * s.device_width() as i32 + x) as usize];
            r.abs_diff(tone.r) < 24 && g.abs_diff(tone.g) < 24 && b.abs_diff(tone.b) < 24
        };
        let (xs, ys) = (d.x..d.x + d.width as i32, d.y..d.y + d.height as i32);
        (
            xs.clone().find(|&x| ys.clone().any(|y| green(x, y))),
            ys.clone().find(|&y| xs.clone().any(|x| green(x, y))),
        )
    };
    // The list 264 px wide at 1176 with one person under the second caption,
    // and the column of faces, 60 px wide at 1220.
    for (scale, listed, last, column) in [
        (1., (1197, 92), (1197, 349), (1235, 54)),
        (1.5, (1795, 137), (1795, 524), (1852, 81)),
        (2., (2394, 183), (2394, 698), (2469, 108)),
    ] {
        let draw = |w: u32, scene: &ChatScene| {
            let mut s = Surface::scaled(w, 420, scale);
            scene.draw(&mut s);
            s
        };
        let scene = people(1440, 420);
        let s = draw(1440, &scene);
        assert_eq!(corner(&scene, &s, 0), listed, "at {scale}");
        assert_eq!(corner(&scene, &s, 5), last, "at {scale}");
        if scale == 1.5 {
            assert_eq!(dot(&scene, &s), (Some(1836), Some(178)));
        }
        let mut scene = people(1280, 420);
        scene.activate(Control::Roster);
        scene.relayout();
        assert_eq!(scene.geometry.roster.width, 60);
        let s = draw(1280, &scene);
        assert_eq!(corner(&scene, &s, 0), column, "at {scale}");
        if scale == 1.5 {
            assert_eq!(dot(&scene, &s), (Some(1892), Some(122)));
        }
    }
}

#[test]
fn installed_bots_follow_presence_and_open_their_card_without_human_actions() {
    let mut scene =
        ChatScene::connected(1280, 700, "Klub".into(), "Ja".into(), vec!["ogólny".into()]);
    let bot = |online| stellarr_client::RosterBot {
        author_id: "bot-id".into(),
        slug: "music".into(),
        name: "Music".into(),
        online,
    };
    scene.roster_bots(vec![bot(false)]);
    let human = demo_member("a".into(), "Music".into(), true);
    scene.roster_members(&[human]);
    assert_eq!(scene.shell.members.len(), 2);
    assert!(!scene.roster_bot("a"));
    assert!(!scene.reachable(&scene.shell.members[1]));
    scene.roster_bots(vec![bot(true)]);
    assert_eq!(scene.shell.members.len(), 2);
    assert!(scene.reachable(&scene.shell.members[1]));
    assert_eq!(
        scene.menu_slots("bot-id", Origin::Row { more: false }),
        vec![Slot::Item(MenuItem::Profile)]
    );
    scene.show_card(1);
    assert!(
        matches!(scene.take_action(), Some(Action::Chat(_,stellarr_client::chat_ops::Op::BotCard(id))) if id=="bot-id")
    );
    scene.roster_bots(vec![]);
    assert_eq!(scene.shell.members.len(), 1);
    assert!(scene.shell.card.is_none());
}
