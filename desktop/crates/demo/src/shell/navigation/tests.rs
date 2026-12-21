use super::*;
use stellarr_client::chat_ops::{
    Op,
    admin::{
        self, Request,
        order::{Change, Target},
    },
};

fn scene() -> ChatScene {
    scene_at(1280, 800)
}
fn scene_at(w: u32, h: u32) -> ChatScene {
    let mut scene = ChatScene::connected(
        w,
        h,
        "Test".into(),
        "Ja".into(),
        vec!["one".into(), "two".into()],
    );
    scene.channels(vec![Default::default(); 2]);
    scene.voice = Some(stellarr_client::voice::fixture());
    scene.me_id("ja".into());
    let rooms = [
        ("one", "text", "a"),
        ("Przy ognisku", "voice", "a"),
        ("two", "text", "b"),
        ("Planowanie", "voice", "b"),
    ]
    .map(|(name, kind, section)| admin::Room {
        id: name.into(),
        kind: kind.into(),
        name: name.into(),
        section_id: Some(section.into()),
        topic: String::new(),
        user_limit: 1,
    });
    let sections = ["a", "b", "c"].map(|id| admin::access::Section {
        id: id.into(),
        name: id.into(),
    });
    scene.navigation(
        Arc::new(Layout {
            rooms: rooms.to_vec(),
            sections: sections.to_vec(),
        }),
        &["one".into(), "two".into()],
    );
    scene
}
fn point(s: &ChatScene, c: Control, dy: i32) -> Event {
    let r = s
        .controls()
        .into_iter()
        .find(|(row, _)| *row == c)
        .unwrap()
        .1;
    Event::Move(r.x + 56, r.y + dy)
}
fn drag(s: &mut ChatScene, from: Control, dy: i32, to: Control) {
    for e in [point(s, from, dy), Event::Down, point(s, to, 23), Event::Up] {
        s.event(e, 0);
    }
}
#[test]
fn merged_sections_collapse_and_reorder_by_id() {
    let mut s = scene();
    let mut rows = vec![];
    s.nav(|c, _| rows.push(c));
    assert_eq!(
        rows,
        [
            Group(0),
            Channel(0),
            ThreadList(0),
            Voice(0),
            Group(1),
            Channel(1),
            ThreadList(1),
            Voice(1),
            Group(2)
        ]
    );
    s.activate(Group(0));
    let mut next = (*s.shell.navigation.as_ref().unwrap().layout).clone();
    next.sections.swap(0, 1);
    next.rooms.reverse();
    s.navigation(Arc::new(next), &["one".into(), "two".into()]);
    rows.clear();
    s.nav(|c, _| rows.push(c));
    assert_eq!(
        rows,
        [
            Group(0),
            Channel(1),
            ThreadList(1),
            Voice(0),
            Group(1),
            Group(2)
        ]
    );
    assert_eq!(s.active, 0);
    assert_eq!(s.voice.as_ref().unwrap().rooms[0].name, "Planowanie");
}
#[test]
fn only_visible_drafts_survive_scope_replacement() {
    let mut s = scene();
    s.rooms[0].draft.body = "Secret".into();
    s.rooms[1].draft.body = "Continue".into();
    let mut new = scene();
    new.restore_drafts(
        s,
        &["one".into(), "two".into()],
        &["two".into(), "new".into()],
    );
    assert_eq!(new.rooms[0].draft.body, "Continue");
    assert!(new.rooms[1].draft.body.is_empty());
}
#[test]
fn room_moves_require_permission_and_track_snapshot() {
    let mut s = scene();
    drag(&mut s, Channel(0), 4, Channel(1));
    assert!(s.take_action().is_none());
    s.composer_permissions(vec!["manageChannels".into()]);
    drag(&mut s, Channel(0), 4, Voice(1));
    assert!(s.take_action().is_none());
    drag(&mut s, Channel(0), 4, Channel(1));
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(
            0,
            Op::Admin(Request::Order(Some(Change {
                index: 0,
                target: Target::Beside {
                    other: 2,
                    after: true
                },
                ..
            })))
        ))
    ));
    let mut s = scene();
    s.composer_permissions(vec!["manageChannels".into()]);
    drag(&mut s, Group(0), 4, Group(1));
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(
            0,
            Op::Admin(Request::Order(Some(Change {
                index: 0,
                target: Target::SectionBeside {
                    other: 1,
                    after: true
                },
                ..
            })))
        ))
    ));
}
#[test]
fn staff_move_checks_identity_at_release_and_self_uses_join() {
    let mut s = scene();
    drag(&mut s, Voice(0), 44, Voice(1));
    assert!(s.take_action().is_none());
    s.composer_permissions(vec!["moderateMembers".into()]);
    for e in [point(&s, Voice(0), 44), Event::Down, point(&s, Voice(1), 8)] {
        s.event(e, 0);
    }
    s.voice
        .as_mut()
        .unwrap()
        .members
        .get_mut("Przy ognisku")
        .unwrap()
        .remove(0);
    s.event(Event::Up, 0);
    assert!(s.take_action().is_none());
    drag(&mut s, Voice(0), 44, Voice(1));
    assert!(
        matches!(s.take_action(),Some(Action::Chat(0,Op::Admin(Request::VoiceMembers(Some(change))))) if change.member.user_id=="Norbert Rak" && change.to.as_ref().unwrap().id=="Planowanie")
    );
    let mut s = scene();
    s.me_id("Mira Lis".into());
    let v = s.voice.as_mut().unwrap();
    let occupant = v.members.get_mut("Przy ognisku").unwrap().pop().unwrap();
    v.members.insert("Planowanie".into(), vec![occupant]);
    drag(&mut s, Voice(0), 44, Voice(1));
    assert_eq!(s.voice.as_ref().unwrap().current, None);
    s.voice.as_mut().unwrap().members.remove("Planowanie");
    drag(&mut s, Voice(0), 44, Voice(1));
    assert_eq!(s.voice.as_ref().unwrap().current, Some(1));
    assert!(s.take_action().is_none());
}

#[test]
fn section_tools_use_the_visible_section_and_require_manage_channels() {
    let mut s = scene();
    assert!(s.empty_section(2));
    assert!(
        !s.controls()
            .iter()
            .any(|(c, _)| matches!(c, RailSettings(_)))
    );
    s.composer_permissions(vec!["manageChannels".into()]);
    let r = s
        .controls()
        .into_iter()
        .find(|(row, _)| *row == RailSettings(Some(1)))
        .unwrap()
        .1;
    for event in [Event::Move(r.x + 5, r.y + 5), Event::Down, Event::Up] {
        s.event(event, 0);
    }
    assert!(
        matches!(s.take_action(),Some(Action::Chat(0,Op::Admin(Request::Access(admin::access::Action::Arrange(section))))) if section.id=="b")
    );
    let mut s = scene();
    s.composer_permissions(vec!["manageChannels".into()]);
    s.activate(RailSettings(None));
    assert!(s.tools.is_open());
}

fn carry(s: &mut ChatScene, c: Control) {
    s.focus.focused = Some(c);
    assert!(s.event(Event::Text(" ".into()), 0));
    assert!(s.rail_drag_status().is_some());
    s.event(Event::Key(Key::Down), 1);
}

#[test]
fn keyboard_drop_cancel_revoke_and_resize() {
    for finish in [
        Event::Key(Key::Enter),
        Event::Text(" ".into()),
        Event::Tab { reverse: false },
    ] {
        let mut s = scene();
        s.composer_permissions(vec!["manageChannels".into()]);
        carry(&mut s, Channel(0));
        assert!(s.rail_drag_status().unwrap().contains("two"));
        assert!(s.event(finish, 2));
        assert_eq!(s.focus.focused, Some(Channel(0)));
        assert!(matches!(
            s.take_action(),
            Some(Action::Chat(
                0,
                Op::Admin(Request::Order(Some(Change {
                    index: 0,
                    target: Target::Beside {
                        other: 2,
                        after: false
                    },
                    ..
                })))
            ))
        ));
    }
    let mut s = scene();
    s.composer_permissions(vec!["manageChannels".into()]);
    carry(&mut s, Voice(0));
    s.event(Event::Key(Key::Escape), 2);
    assert_eq!(s.focus.focused, Some(Voice(0)));
    carry(&mut s, Voice(0));
    s.resize(980, 710);
    s.event(Event::Key(Key::Enter), 3);
    assert!(s.rail_drag_status().is_none());
    carry(&mut s, Voice(0));
    s.composer_permissions(vec![]);
    s.event(Event::Key(Key::Enter), 3);
    assert_eq!(s.voice.as_ref().unwrap().current, None);
    assert!(s.take_action().is_none());
    s.focus.focused = Some(ThreadList(0));
    s.event(Event::Text(" ".into()), 0);
    assert!(s.rail_drag_status().is_none());
}

#[test]
fn keyboard_section_and_voice_restore_by_id() {
    for (before, after) in [(Group(0), Group(1)), (Voice(0), Voice(1))] {
        let mut s = scene();
        s.composer_permissions(vec!["manageChannels".into()]);
        carry(&mut s, before);
        s.event(Event::Key(Key::Enter), 2);
        assert!(s.take_action().is_some());
        let mut next = (*s.shell.navigation.as_ref().unwrap().layout).clone();
        next.sections.swap(0, 1);
        next.rooms.reverse();
        s.navigation(Arc::new(next), &["one".into(), "two".into()]);
        assert_eq!(s.focus.focused, Some(after));
        assert_eq!(s.voice.as_ref().unwrap().current, None);
    }
    let mut s = scene();
    s.composer_permissions(vec!["moderateMembers".into()]);
    carry(&mut s, Occupant(0, 0));
    s.event(Event::Key(Key::Enter), 2);
    assert!(
        matches!(s.take_action(),Some(Action::Chat(0,Op::Admin(Request::VoiceMembers(Some(change))))) if change.member.user_id=="Mira Lis" && change.to.as_ref().unwrap().id=="Planowanie")
    );
}

#[test]
fn drag_scroll_is_timed_and_bounded() {
    let mut s = scene();
    s.composer_permissions(vec!["manageChannels".into()]);
    s.geometry.rail.height = 174;
    let r = s.geometry.rail;
    for event in [
        point(&s, Channel(0), 10),
        Event::Down,
        Event::Move(r.x + 60, r.y + 174),
    ] {
        s.event(event, 1);
    }
    assert!(s.rail_tick(16));
    assert_eq!(s.shell.rail_y, 0);
    assert!(s.rail_tick(17));
    assert_eq!(s.shell.rail_y, 14);
    for i in 2..40 {
        s.rail_tick(1 + 16 * i);
    }
    assert_eq!(s.shell.rail_y, s.nav(|_, _| {}) - 174);
    assert!(!s.rail_tick(800));
    s.event(Event::Blur, 801);
    assert!(!s.dragging_rail());
    assert!(s.take_action().is_none());
}

#[test]
#[ignore = "local CPU timing"]
fn rail_preview_benchmark() {
    let mut s = scene();
    s.composer_permissions(vec!["manageChannels".into()]);
    let mut layout = (*s.shell.navigation.as_ref().unwrap().layout).clone();
    for i in 0..500 {
        layout.sections.push(admin::access::Section {
            id: i.to_string(),
            name: i.to_string(),
        });
    }
    s.navigation(Arc::new(layout), &["one".into(), "two".into()]);
    carry(&mut s, Channel(0));
    let mut samples = vec![];
    for i in 0..110 {
        let start = std::time::Instant::now();
        let rows = s.controls();
        std::hint::black_box(s.shifted_rail(&rows).unwrap());
        if i >= 10 {
            samples.push(start.elapsed().as_micros())
        }
    }
    samples.sort();
    println!(
        "503 sections, controls + drag preview, us p50={} p95={} max={}",
        samples[49], samples[94], samples[99]
    );
}

fn shot(s: &ChatScene, dir: &std::path::Path, name: &str) {
    use std::io::Write;
    let (w, h) = (s.geometry.w, s.geometry.h);
    let mut surface = Surface::new(w, h);
    s.draw(&mut surface);
    let mut file = std::io::BufWriter::new(
        std::fs::File::create(dir.join(format!("rail-{name}-{w}.ppm"))).unwrap(),
    );
    write!(file, "P6\n{w} {h}\n255\n").unwrap();
    for pixel in surface.pixels().as_chunks::<4>().0 {
        file.write_all(&pixel[..3]).unwrap()
    }
    file.flush().unwrap();
}

#[test]
#[ignore = "writes rail previews to STELLARR_PREVIEW_DIR"]
fn rail_preview() {
    let dir = std::path::PathBuf::from(std::env::var_os("STELLARR_PREVIEW_DIR").unwrap());
    for (w, h) in [(320, 700), (680, 680), (1280, 800), (1440, 900)] {
        let mut s = scene_at(w, h);
        s.composer_permissions(vec!["manageChannels".into(), "manageServer".into()]);
        s.servers(
            vec!["Test".into(), "Klub Nocny".into(), "Pracownia".into()],
            0,
        );
        s.unread(vec![0, 3]);
        if w < 768 {
            s.activate(Menu);
        }
        shot(&s, &dir, "base");
        let r = s
            .controls()
            .into_iter()
            .find(|(c, _)| *c == Channel(1))
            .unwrap()
            .1;
        s.event(Event::Move(r.x + 20, r.y + 10), 0);
        shot(&s, &dir, "hover");
        s.social
            .list
            .conversations
            .push(stellarr_client::social::Conversation {
                id: "dm".into(),
                peer: Default::default(),
                unread: 3,
                encryption: None,
            });
        for (c, name) in [(Directory, "launcher"), (Server(1), "tip")] {
            let r = s
                .controls()
                .into_iter()
                .find(|(row, _)| *row == c)
                .unwrap()
                .1;
            s.event(Event::Move(r.x + 20, r.y + 20), 0);
            s.tick(1000);
            s.tick(2000);
            shot(&s, &dir, name);
        }
    }
}

#[test]
fn server_tiles_only_draw_current_local_icon() {
    let mut s = scene();
    s.servers(vec!["Studio".into()], 0);
    let mut surface = Surface::new(1280, 800);
    let mut pixel = |s: &ChatScene| {
        s.draw(&mut surface);
        let at = (102 * 1280 + 34) * 4;
        surface.pixels()[at..at + 3].to_vec()
    };
    let fallback = pixel(&s);
    s.server_icon(0, Some("/assets/one".into()));
    assert_eq!(pixel(&s), fallback);
    s.image(
        "/assets/one".into(),
        64,
        64,
        [12, 34, 56, 255].repeat(64 * 64),
    );
    assert_eq!(pixel(&s), [12, 34, 56]);
    s.server_icon(0, Some("/assets/two".into()));
    assert_eq!(pixel(&s), fallback);
    s.server_icon(0, Some("https://example.invalid/icon".into()));
    assert!(!s.shell.server_icons.contains_key(&0));
    s.server_icon(0, None);
    assert_eq!(pixel(&s), fallback);
}

#[test]
fn accessibility_announces_keyboard_drag() {
    let mut scene = scene();
    scene.composer_permissions(vec!["manageChannels".into()]);
    scene.focus.focused = Some(Channel(0));
    let tree = |s: &ChatScene| crate::accessibility::Snapshot::new(1., None, Some(s));
    assert!(
        tree(&scene)
            .items
            .iter()
            .any(|i| i.focused && i.node.description().is_some())
    );
    let status = |s: &ChatScene| {
        let item = tree(s)
            .items
            .into_iter()
            .find(|i| i.node.role() == accesskit::Role::Status)
            .unwrap();
        assert_eq!(item.node.live(), Some(accesskit::Live::Assertive));
        item.node.label().map(str::to_owned)
    };
    assert!(status(&scene).is_none());
    carry(&mut scene, Channel(0));
    assert_eq!(status(&scene), scene.rail_drag_status());
    scene.event(Event::Key(Key::Escape), 2);
    let cancel = status(&scene).unwrap();
    carry(&mut scene, Channel(0));
    scene.event(Event::Key(Key::Enter), 3);
    assert_ne!(status(&scene).unwrap(), cancel);
}
