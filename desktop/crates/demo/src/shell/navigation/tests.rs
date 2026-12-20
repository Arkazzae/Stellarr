use super::*;
use stellarr_client::chat_ops::{
    Op,
    admin::{
        self, Request,
        order::{Change, Target},
    },
};

fn scene() -> ChatScene {
    let mut scene = ChatScene::connected(
        1280,
        800,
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
