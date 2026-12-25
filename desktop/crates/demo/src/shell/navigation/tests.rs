use super::*;
use stellarr_client::chat_ops::{
    Op, ResultView,
    admin::{self, Request, order::Target},
};
use stellarr_ui::motion::{Reduce, STANDARD};

fn scene() -> ChatScene {
    scene_at(1280, 800)
}
fn scene_at(w: u32, h: u32) -> ChatScene {
    let mut scene = ChatScene::writing(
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
/// The number and the content of the move just asked for.
fn asked(s: &mut ChatScene) -> Option<(u64, Request)> {
    match s.take_action()? {
        Action::Chat(0, Op::Tagged(tag, op)) => match *op {
            Op::Admin(request) => Some((tag, request)),
            _ => None,
        },
        _ => None,
    }
}
fn target(s: &mut ChatScene) -> Option<(usize, Target)> {
    match asked(s)?.1 {
        Request::Order(Some(change)) => Some((change.index, change.target)),
        _ => None,
    }
}
fn answer(s: &mut ChatScene, tag: u64, view: ResultView) {
    s.chat_result(0, ResultView::Tagged(tag, Box::new(view)));
}
/// The channels of each kind in the order the rail shows, by name.
fn shown(s: &ChatScene) -> Vec<String> {
    let nav = s.shell.navigation.as_ref().unwrap();
    let mut out = vec![];
    for (i, g) in nav.groups.iter().enumerate() {
        out.push(format!("[{}]", nav.title(i)));
        out.extend(g.rows.iter().map(|r| nav.layout.rooms[r.1].name.clone()));
    }
    out
}
/// Picks up `from` by its top and lets it go `by` px lower.
fn carry_by(s: &mut ChatScene, from: Control, by: i32) {
    let Event::Move(x, y) = point(s, from, 4) else {
        unreachable!()
    };
    for e in [
        Event::Move(x, y),
        Event::Down,
        Event::Move(x, y + by),
        Event::Up,
    ] {
        s.event(e, 0);
    }
}
/// One thread with one answer.
fn thread() -> Vec<stellarr_client::chat_ops::Thread> {
    let mut list = vec![];
    let root = stellarr_client::Quote {
        id: "root".into(),
        author_name: "Ada Nowak".into(),
        preview: "Kto idzie?".into(),
    };
    let at = "2026-12-19T17:40:00Z".into();
    stellarr_client::chat_ops::Thread::count_reply(&mut list, root, at);
    list
}
/// The picture of the servers and the channels beside them, and what a reader
/// finds in the window.
pub(super) fn looks(s: &ChatScene) -> (Vec<u8>, Vec<String>) {
    let mut surface = Surface::new(s.geometry.w, s.geometry.h);
    s.draw(&mut surface);
    let row = surface.width() as usize * 4;
    let end = s.geometry.rail.x as usize + s.geometry.rail.width as usize;
    let rows = surface.pixels().chunks(row);
    let picture = rows.flat_map(|row| &row[..end * 4]).copied().collect();
    let tree = crate::accessibility::Snapshot::new(1., None, Some(s));
    let names = tree.items.iter().filter_map(|i| i.node.label());
    (picture, names.map(str::to_owned).collect())
}
/// The channels as somebody else leaves them, by a change of one's own.
fn changed(s: &mut ChatScene, ids: &[&str], change: impl FnOnce(&mut Layout)) {
    let mut layout = s.rail_layout().unwrap().clone();
    change(&mut layout);
    let ids: Vec<_> = ids.iter().map(|id| id.to_string()).collect();
    s.navigation(Arc::new(layout), &ids);
}

#[test]
fn what_somebody_else_changes_is_drawn_and_named() {
    let mut s = scene();
    let room = |id: &str, kind: &str| admin::Room {
        id: id.into(),
        kind: kind.into(),
        name: id.into(),
        section_id: Some("a".into()),
        topic: String::new(),
        user_limit: 0,
    };
    let ids = ["one", "two", "three"];
    let mut before = looks(&s);
    let mut step = |s: &ChatScene, there: &[&str], gone: &[&str]| {
        let now = looks(s);
        assert!(now.0 != before.0, "{there:?} {gone:?}: the same picture");
        let named = |name: &&str| now.1.iter().any(|n| n == name);
        assert!(there.iter().all(named), "{there:?}: {:?}", now.1);
        assert!(!gone.iter().any(named), "{gone:?}: {:?}", now.1);
        before = now;
    };
    changed(&mut s, &ids, |l| l.rooms.push(room("three", "text")));
    step(&s, &["three"], &[]);
    changed(&mut s, &ids, |l| l.rooms.push(room("Taras", "voice")));
    step(&s, &["Taras"], &[]);
    changed(&mut s, &ids, |l| {
        l.sections.push(admin::access::Section {
            id: "d".into(),
            name: "Plany".into(),
        })
    });
    step(&s, &["Plany"], &[]);
    changed(&mut s, &ids, |l| {
        l.rooms[4].name = "trzy".into();
        l.sections[3].name = "Zamiary".into();
    });
    step(&s, &["trzy", "Zamiary"], &["three", "Plany"]);
    changed(&mut s, &ids, |l| l.sections.swap(0, 3));
    step(&s, &["trzy"], &[]);
    changed(&mut s, &ids, |l| {
        l.rooms.truncate(4);
        l.sections.retain(|s| s.id != "d");
    });
    step(&s, &["one"], &["trzy", "Taras", "Zamiary"]);
    // Somebody leaves a voice channel.
    s.voice.as_mut().unwrap().members.clear();
    step(&s, &["Przy ognisku"], &[]);
}

#[test]
fn the_same_channels_again_disturb_nothing() {
    let mut s = scene();
    let e = point(&s, Channel(1), 4);
    s.event(e, 0);
    s.event(Event::Down, 0);
    let scope = s.shell.access_scope;
    let pressed = s.focus.pressed;
    assert!(pressed.is_some());
    changed(&mut s, &["one", "two"], |_| {});
    assert_eq!(s.shell.access_scope, scope);
    assert_eq!(s.focus.pressed, pressed);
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
            Voice(0),
            Occupant(0, 0),
            Occupant(0, 1),
            Occupant(0, 2),
            Group(1),
            Channel(1),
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
    assert_eq!(rows, [Group(0), Channel(1), Voice(0), Group(1), Group(2)]);
    assert_eq!(s.active, 0);
    assert_eq!(s.voice.as_ref().unwrap().rooms[0].name, "Planowanie");
}
#[test]
fn only_visible_drafts_survive_scope_replacement() {
    let mut s = scene();
    s.rooms[0].draft.body = "Secret".into();
    s.rooms[1].draft.body = "Continue".into();
    let at = stellarr_client::chat_ops::agenda::clock::parse("2026-12-24T18:00:00Z");
    s.rooms[1].send_at = at;
    assert!(
        s.threads
            .put_draft(&(1, "root".into()), || Draft::kept("Reply"))
    );
    s.timing.threads.insert((1, "root".into()), at.unwrap());
    let mut new = scene();
    new.restore_drafts(
        s,
        &["one".into(), "two".into()],
        &["two".into(), "new".into()],
    );
    assert_eq!(new.rooms[0].draft.body, "Continue");
    assert!(at.is_some() && new.rooms[0].send_at == at);
    assert_eq!(new.timing.threads.get(&(0, "root".into())), at.as_ref());
    assert!(new.rooms[1].draft.body.is_empty());
}
#[test]
fn a_channel_lands_at_the_nearest_place_among_its_kind() {
    let mut s = scene();
    drag(&mut s, Channel(0), 4, Channel(1));
    assert!(asked(&mut s).is_none(), "members sort nothing");

    let moved = |from, by| {
        let mut s = scene();
        s.composer_permissions(vec!["manageChannels".into()]);
        carry_by(&mut s, from, by);
        (target(&mut s), shown(&s))
    };
    let beside = |other, after| Some((0, Target::Beside { other, after }));
    // One stands at 54, two at 256 and the empty section's list at 362.
    assert_eq!(moved(Channel(0), 5).0, None, "still a click");
    assert_eq!(moved(Channel(0), 60).0, None, "nearest to where it was");
    assert_eq!(moved(Channel(0), 170).0, beside(2, false));
    assert_eq!(moved(Channel(0), 200).0, beside(2, true));
    let (target, rail) = moved(Channel(0), 900);
    assert_eq!(target, Some((0, Target::Section(Some("c".into())))));
    assert_eq!(
        rail,
        [
            "[a]",
            "Przy ognisku",
            "[b]",
            "two",
            "Planowanie",
            "[c]",
            "one"
        ]
    );
    // Over the sections, where loose channels go while there are none.
    let (target, rail) = moved(Channel(0), -500);
    assert_eq!(target, Some((0, Target::Section(None))));
    assert_eq!(
        &rail[..3],
        [&format!("[{}]", web!("shell.textChannels")), "one", "[a]"]
    );

    // A section goes with all it holds and takes the space under it along.
    let after = |other| Some((0, Target::SectionBeside { other, after: true }));
    let before = |other| {
        Some((
            0,
            Target::SectionBeside {
                other,
                after: false,
            },
        ))
    };
    assert_eq!(moved(Group(0), 40).0, None);
    let (target, rail) = moved(Group(0), 106);
    assert_eq!(target, before(2));
    assert_eq!(&rail[..3], ["[b]", "two", "Planowanie"]);
    assert_eq!(moved(Group(0), 300).0, after(2));
}
#[test]
fn a_folded_section_takes_a_channel_at_its_end() {
    let mut s = scene();
    s.composer_permissions(vec!["manageChannels".into()]);
    s.activate(Group(1));
    s.focus.focused = Some(Channel(0));
    s.event(Event::Text(" ".into()), 0);
    s.event(Event::Key(Key::Down), 1);
    let lift = s.rail_lift().unwrap();
    assert_eq!(lift.into, Some(1), "its caption lights up");
    s.event(Event::Text(" ".into()), 2);
    let after = Target::Beside {
        other: 2,
        after: true,
    };
    assert_eq!(target(&mut s), Some((0, after)));
    // The row is out of sight, so the caption that shows it has the focus.
    assert_eq!(s.focus.focused, Some(Group(1)));
    assert!(s.shell.settle.is_none());
}
#[test]
fn a_new_order_shows_at_once_and_goes_back_when_refused() {
    let mut s = scene();
    s.composer_permissions(vec!["manageChannels".into()]);
    let first = shown(&s);
    let start = s.shell.navigation.as_ref().unwrap().layout.clone();
    let ids = ["one".to_string(), "two".to_string()];
    carry_by(&mut s, Channel(0), 200);
    let once = shown(&s);
    let (a, _) = asked(&mut s).unwrap();
    // As far as the section under it is tall now.
    carry_by(&mut s, Group(0), 138);
    let twice = shown(&s);
    let (b, _) = asked(&mut s).unwrap();
    assert!(first != once && once != twice && !s.tools.is_open());

    // The first change comes back from the server while the second is on its
    // way: the rail stays ahead of it.
    let middle = {
        let mut moves = s.shell.moves.iter();
        moves.next();
        assert!(moves.next().is_some());
        let place = Target::Beside {
            other: 2,
            after: true,
        };
        Arc::new(start.moved(0, &place).unwrap())
    };
    s.navigation(middle, &ids);
    assert_eq!(shown(&s), twice);

    // Neither went through: the rail is where it began, and says so.
    let refusal = || ResultView::Error("nie");
    answer(&mut s, a, refusal());
    assert_eq!(shown(&s), twice);
    answer(&mut s, b, refusal());
    assert_eq!(shown(&s), first);
    let failed = web!("rail.sectionOrderFailed");
    assert_eq!(s.shell.move_error.as_deref(), Some(failed));
    let tree = crate::accessibility::Snapshot::new(1., None, Some(&s));
    assert!(tree.items.iter().any(|i| i.node.label() == Some(failed)));

    // The next move clears it, and one that goes through says nothing.
    carry_by(&mut s, Channel(0), 200);
    assert!(s.shell.move_error.is_none());
    let (c, _) = asked(&mut s).unwrap();
    answer(&mut s, c, ResultView::Done);
    assert_eq!(shown(&s), once);
    assert!(s.shell.move_error.is_none() && s.shell.moves.is_empty());
}
/// The button goes down on `c`, somebody else changes the channels, and it
/// comes up where it went down.
fn press_through(s: &mut ChatScene, c: Control, change: impl FnOnce(&mut Layout)) {
    for e in [point(s, c, 4), Event::Down] {
        s.event(e, 0);
    }
    changed(s, &["one", "two"], change);
    s.event(Event::Up, 0);
}
#[test]
fn a_channel_held_while_the_channels_change_is_the_one_that_opens() {
    let mut s = scene();
    press_through(&mut s, Channel(1), |l| {
        l.sections.pop();
    });
    assert_eq!(s.take_action(), Some(Action::Select(1)));
    // The other voice channel comes to stand first among them, and this one
    // has its number from now on.
    let joined = |s: &ChatScene| {
        let v = s.voice.as_ref().unwrap();
        v.current.map(|i| v.rooms[i].id.clone())
    };
    let mut s = scene();
    press_through(&mut s, Voice(1), |l| l.rooms.swap(1, 3));
    assert_eq!(joined(&s), Some("Planowanie".into()));
    // They change places, so that the other one is under the pointer.
    let mut s = scene();
    s.voice.as_mut().unwrap().members.clear();
    let place = |s: &ChatScene, c| s.controls().into_iter().find(|b| b.0 == c).unwrap().1;
    let at = place(&s, Voice(1));
    press_through(&mut s, Voice(1), |l| {
        l.rooms[1].section_id = Some("b".into());
        l.rooms[3].section_id = Some("a".into());
    });
    assert_eq!(place(&s, Voice(0)), at);
    assert_eq!(joined(&s), None);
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
    let (tag, request) = asked(&mut s).unwrap();
    assert!(
        matches!(request, Request::VoiceMembers(Some(change)) if change.member.user_id == "Norbert Rak" && change.to.as_ref().unwrap().id == "Planowanie")
    );
    // On the way there, nobody picks them up again; the rest can be moved.
    assert!(!s.occupant_movable("Norbert Rak") && s.occupant_movable("Stefan Król"));
    answer(&mut s, tag, ResultView::Error("nie"));
    assert!(s.occupant_movable("Norbert Rak"));
    assert!(s.shell.move_error.as_ref().unwrap().contains("Norbert Rak"));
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
    use crate::chat_ops::sheet::{Pane, Scope};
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
    assert_eq!(
        s.sheet_target(),
        Some((Scope::Section("b".into()), Pane::Room, "text", None)),
        "a section's gear opens its settings"
    );
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Admin(Request::Sheet)))
    ));
    // With every channel filed, the header's plus names a text channel.
    let mut s = scene();
    s.composer_permissions(vec!["manageChannels".into()]);
    s.activate(RailSettings(None));
    assert_eq!(
        s.sheet_target(),
        Some((Scope::NewChannel, Pane::Room, "text", None))
    );
    // A loose voice room brings its caption back, and the plus moves there.
    let mut s = scene();
    s.composer_permissions(vec!["manageChannels".into()]);
    let mut next = (*s.shell.navigation.as_ref().unwrap().layout).clone();
    next.rooms[3].section_id = None;
    s.navigation(Arc::new(next), &["one".into(), "two".into()]);
    let controls = s.controls();
    assert!(controls.iter().any(|(c, _)| *c == RailSettings(Some(0))));
    assert!(controls.iter().all(|(c, _)| *c != RailSettings(None)));
    let labels = |s: &ChatScene| -> Vec<String> {
        crate::accessibility::Snapshot::new(1., None, Some(s))
            .items
            .iter()
            .filter_map(|i| i.node.label().map(str::to_owned))
            .collect()
    };
    let names = labels(&s);
    assert!(names.iter().any(|n| n == "Utwórz kanał głosowy"));
    assert!(names.iter().any(|n| n == "Ustawienia sekcji b"));
    s.activate(RailSettings(Some(0)));
    assert_eq!(
        s.sheet_target(),
        Some((Scope::NewChannel, Pane::Room, "voice", None))
    );
}

fn carry(s: &mut ChatScene, c: Control) {
    s.focus.focused = Some(c);
    assert!(s.event(Event::Text(" ".into()), 0));
    assert!(s.rail_drag_status().is_some());
    s.event(Event::Key(Key::Down), 1);
}

#[test]
fn keyboard_drop_cancel_revoke_and_resize() {
    for finish in [Event::Key(Key::Enter), Event::Text(" ".into())] {
        let mut s = scene();
        s.composer_permissions(vec!["manageChannels".into()]);
        carry(&mut s, Channel(0));
        let status = s.rail_drag_status().unwrap();
        assert!(status.contains("1 z 2") && status.contains('b'), "{status}");
        // Tab leaves it in hand.
        s.event(Event::Tab { reverse: false }, 2);
        assert_eq!(s.rail_drag_status().unwrap(), status);
        assert!(s.event(finish, 2));
        assert_eq!(s.focus.focused, Some(Channel(0)));
        let place = Target::Beside {
            other: 2,
            after: false,
        };
        assert_eq!(target(&mut s), Some((0, place)));
    }
    let mut s = scene();
    s.composer_permissions(vec!["manageChannels".into()]);
    carry(&mut s, Voice(0));
    s.event(Event::Key(Key::Escape), 2);
    assert_eq!(s.focus.focused, Some(Voice(0)));
    carry(&mut s, Voice(0));
    s.resize(980, 710);
    assert!(s.rail_drag_status().is_none());
    carry(&mut s, Voice(0));
    s.composer_permissions(vec![]);
    s.event(Event::Key(Key::Enter), 3);
    assert_eq!(s.voice.as_ref().unwrap().current, None);
    assert!(s.take_action().is_none());
    s.channel_threads(0, thread());
    s.focus.focused = Some(ThreadList(0));
    s.event(Event::Text(" ".into()), 0);
    assert!(s.rail_drag_status().is_none());
}

#[test]
fn keyboard_section_and_voice_restore_by_id() {
    for (row, moved, after) in [
        (Group(0), Group(1), Group(0)),
        (Voice(0), Voice(0), Voice(1)),
    ] {
        let mut s = scene();
        s.composer_permissions(vec!["manageChannels".into()]);
        carry(&mut s, row);
        s.event(Event::Key(Key::Enter), 2);
        assert!(target(&mut s).is_some());
        assert_eq!(s.focus.focused, Some(moved));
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
    let (_, request) = asked(&mut s).unwrap();
    assert!(
        matches!(request, Request::VoiceMembers(Some(change)) if change.member.user_id == "Mira Lis" && change.to.as_ref().unwrap().id == "Planowanie")
    );
}

#[test]
fn sitting_down_is_an_arrival_and_changing_channels_is_not() {
    let mut s = scene();
    s.me_id("Mira Lis".into());
    let sit = |s: &mut ChatScene, room: Option<&str>, now| {
        let v = s.voice.as_mut().unwrap();
        let mut me = None;
        for list in v.members.values_mut() {
            if let Some(n) = list.iter().position(|m| m.user_id == "Mira Lis") {
                me = Some(list.remove(n));
            }
        }
        if let Some(room) = room {
            let me = me.unwrap_or_else(|| stellarr_client::voice::Member {
                user_id: "Mira Lis".into(),
                ..Default::default()
            });
            v.members.entry(room.into()).or_default().push(me);
        }
        s.rail_tick(now);
        s.shell.seat.arrived
    };
    assert_eq!(sit(&mut s, Some("Przy ognisku"), 100), Some(100));
    // A move comes as two frames, a moment apart and in either order.
    assert_eq!(sit(&mut s, Some("Planowanie"), 5000), Some(100));
    assert_eq!(sit(&mut s, None, 6000), Some(100));
    assert_eq!(sit(&mut s, Some("Przy ognisku"), 7400), Some(100));
    assert_eq!(sit(&mut s, None, 8000), Some(100));
    assert_eq!(sit(&mut s, Some("Przy ognisku"), 9600), Some(9600));
}

#[test]
fn a_group_folds_over_two_hundred_ms_and_then_rests() {
    use stellarr_ui::motion::Reduce;
    let mut s = scene();
    let mut r = Surface::new(1280, 800);
    let mut heights = |s: &ChatScene, now| {
        r.frame(now, Reduce::Off);
        let (spots, _) = s.rail_spots(&mut r);
        let at = spots.iter().find_map(|spot| match spot {
            paint::Spot::Row(Group(1), rect) => Some(rect.y),
            _ => None,
        });
        (at.unwrap(), r.next_frame())
    };
    let (open, still) = heights(&s, 1000);
    assert_eq!(still, None);
    s.activate(Group(0));
    assert_eq!(heights(&s, 1100).0, open, "it starts where it was");
    let (half, moving) = heights(&s, 1150);
    assert!(half < open && moving.is_some());
    let (folded, still) = heights(&s, 1300);
    // Hit-testing goes by the list at rest from the start.
    let rest = s.rail_rect(Group(1)).unwrap().y;
    assert_eq!((folded, still), (rest, None));
    assert!(folded < half);
}

#[test]
fn a_finger_that_holds_still_lifts_a_row_and_then_gets_its_menu() {
    let mut s = scene();
    s.composer_permissions(vec!["manageChannels".into()]);
    // It is carried before the finger moves at all, and lands like any other.
    for e in [point(&s, Channel(0), 4), Event::Lift] {
        s.event(e, 0);
    }
    assert!(s.carries());
    for e in [point(&s, Channel(1), 23), Event::Up] {
        s.event(e, 0);
    }
    let (_, moved) = asked(&mut s).unwrap();
    let mut s = scene();
    s.composer_permissions(vec!["manageChannels".into()]);
    drag(&mut s, Channel(0), 4, Channel(1));
    assert_eq!(asked(&mut s).unwrap().1, moved);
    // Held on, it is put back and its menu opens.
    let at = |s: &ChatScene| point(s, Channel(1), 4);
    let mut s = scene();
    s.composer_permissions(vec!["manageChannels".into()]);
    for e in [at(&s), Event::Lift, Event::Leave, Event::Up] {
        s.event(e, 0);
    }
    assert!(!s.carries() && asked(&mut s).is_none());
    for e in [at(&s), Event::Secondary, Event::Leave] {
        s.event(e, 0);
    }
    assert!(s.shell.channel_menu.is_some());
    // Who may not sort the channels has nothing to lift.
    let mut s = scene();
    for e in [at(&s), Event::Lift] {
        s.event(e, 0);
    }
    assert!(!s.carries());
}

#[test]
fn a_finger_gets_rows_and_buttons_as_large_as_itself() {
    let find = |s: &ChatScene, c| {
        let mut list = s.controls().into_iter();
        list.find(|(row, _)| *row == c).map(|(_, r)| r)
    };
    let mut s = scene();
    s.composer_permissions(vec!["manageChannels".into(), "moderateMembers".into()]);
    let row = find(&s, Channel(0)).unwrap();
    assert_eq!((row.height, find(&s, ChannelCog(0))), (32, None));
    s.pointer_coarse(true);
    // The cogs stand on every row, since a finger hovers over none.
    let row = find(&s, Channel(0)).unwrap();
    let end = row.x + row.width as i32;
    assert_eq!(row.height, 44);
    let cog = Some(Rect::new(end - 44, row.y, 44, 44));
    assert_eq!(find(&s, ChannelCog(0)), cog);
    assert!(find(&s, VoiceCog(0)).is_some());
    let caption = find(&s, Group(0)).unwrap();
    assert_eq!((caption.y + 48, caption.height), (row.y, 48));
    let gear = Some(Rect::new(end - 64, caption.y, 44, 44));
    assert_eq!(find(&s, RailSettings(Some(0))), gear);
    // A seat grows where it can be dragged, and its channel's box with it.
    let voice = find(&s, Voice(0)).unwrap();
    assert_eq!(s.row_main(Voice(0), voice).height, 44);
    let v = s.voice.as_ref().unwrap();
    let mut y = None;
    for (n, someone) in v.members[&v.rooms[0].id].iter().enumerate() {
        let seat = find(&s, Occupant(0, n)).unwrap();
        let carried = s.occupant_movable(&someone.user_id);
        assert_eq!(seat.height, if carried { 44 } else { 30 });
        assert_eq!(seat.y, y.unwrap_or(seat.y));
        y = Some(seat.y + seat.height as i32);
    }
    assert_eq!(y.unwrap() + 4, voice.y + voice.height as i32);
    // Dragging still goes by where the rows stand.
    drag(&mut s, Channel(0), 4, Channel(1));
    assert!(asked(&mut s).is_some());
    s.pointer_coarse(false);
    assert_eq!(find(&s, Channel(0)).unwrap().height, 32);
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

/// What one interaction costs the frame loop: the frames it keeps awake and
/// the time of each, tick and draw into a recorder as the app does.
#[test]
#[ignore = "local CPU timing"]
fn rail_motion_benchmark() {
    let mut s = scene();
    s.composer_permissions(vec!["manageChannels".into(), "manageServer".into()]);
    s.servers(
        vec!["Test".into(), "Klub Nocny".into(), "Pracownia".into()],
        0,
    );
    s.unread(vec![0, 3]);
    fn frame(s: &mut ChatScene, canvas: &mut Surface, now: &mut u64) -> (bool, u128) {
        *now += 16;
        let start = std::time::Instant::now();
        let awake = s.tick(*now);
        canvas.reset();
        s.draw(canvas);
        (awake, start.elapsed().as_micros())
    }
    // Frames until the scene stops asking for one, with their times.
    fn settle(
        s: &mut ChatScene,
        canvas: &mut Surface,
        now: &mut u64,
        times: &mut Vec<u128>,
    ) -> u32 {
        let mut frames = 0;
        loop {
            let (awake, us) = frame(s, canvas, now);
            times.push(us);
            frames += 1;
            if !awake || frames == 60 {
                return frames;
            }
        }
    }
    let mut canvas = Surface::recorder(1280, 800);
    let mut now = 10_000;
    let at = |s: &ChatScene, c: Control| {
        let r = s
            .controls()
            .into_iter()
            .find(|(row, _)| *row == c)
            .unwrap()
            .1;
        Event::Move(r.x + 20, r.y + 12)
    };
    let report = |name: &str, frames: &mut Vec<u32>, times: &mut Vec<u128>| {
        frames.sort();
        times.sort();
        let pick = |p: usize| times[(times.len() - 1) * p / 100];
        println!(
            "{name}: frames awake p50={} max={}, us per frame p50={} p95={} max={}",
            frames[frames.len() / 2],
            frames[frames.len() - 1],
            pick(50),
            pick(95),
            pick(100)
        );
    };
    s.event(Event::Leave, now);
    settle(&mut s, &mut canvas, &mut now, &mut vec![]);
    let mut rest = vec![];
    for _ in 0..200 {
        rest.push(frame(&mut s, &mut canvas, &mut now).1);
    }
    report("rest", &mut vec![0], &mut rest);
    let rows = [
        Channel(0),
        Channel(1),
        Voice(0),
        Group(0),
        Server(1),
        Social,
        Notifications,
    ];
    let (mut frames, mut times) = (vec![], vec![]);
    for _ in 0..20 {
        for c in rows {
            let e = at(&s, c);
            s.event(e, now);
            frames.push(settle(&mut s, &mut canvas, &mut now, &mut times));
        }
    }
    report("hover", &mut frames, &mut times);
    let (mut frames, mut times) = (vec![], vec![]);
    for _ in 0..20 {
        let e = at(&s, Directory);
        s.event(e, now);
        frames.push(settle(&mut s, &mut canvas, &mut now, &mut times));
        s.event(Event::Leave, now);
        frames.push(settle(&mut s, &mut canvas, &mut now, &mut times));
    }
    report("launcher open and close", &mut frames, &mut times);
    let (mut frames, mut times) = (vec![], vec![]);
    for _ in 0..20 {
        let e = at(&s, Channel(1));
        s.event(e, now);
        settle(&mut s, &mut canvas, &mut now, &mut vec![]);
        s.event(Event::Secondary, now);
        frames.push(settle(&mut s, &mut canvas, &mut now, &mut times));
        s.event(Event::Key(Key::Escape), now);
        frames.push(settle(&mut s, &mut canvas, &mut now, &mut times));
    }
    report("channel menu open and close", &mut frames, &mut times);
    let (mut frames, mut times) = (vec![], vec![]);
    for _ in 0..20 {
        let e = at(&s, Group(0));
        s.event(e, now);
        settle(&mut s, &mut canvas, &mut now, &mut vec![]);
        s.event(Event::Down, now);
        s.event(Event::Up, now);
        frames.push(settle(&mut s, &mut canvas, &mut now, &mut times));
    }
    report("section fold and unfold", &mut frames, &mut times);
}

fn shot(s: &ChatScene, dir: &std::path::Path, name: &str) {
    let mut surface = Surface::new(s.geometry.w, s.geometry.h);
    s.draw(&mut surface);
    save(&surface, dir, name)
}
fn save(surface: &Surface, dir: &std::path::Path, name: &str) {
    use std::io::Write;
    let (w, h) = (surface.width(), surface.height());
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
        s.tick(100);
        s.tick(200);
        shot(&s, &dir, "hover");
        s.social
            .list
            .conversations
            .push(stellarr_client::social::Conversation {
                id: "dm".into(),
                peer: Default::default(),
                unread: 3,
                encryption: None,
                last_message: None,
                held: false,
                program: None,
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
        s.shell.muted.insert("one".into());
        open_menu(&mut s, Channel(1));
        shot(&s, &dir, "menu");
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
fn a_muted_member_keeps_the_glyph_atlas_between_frames() {
    let s = scene();
    let mut r = Surface::recorder(1280, 800);
    s.draw(&mut r);
    let veil = |r: &Surface| {
        r.commands()
            .iter()
            .any(|c| (c.rect.width, c.rect.height, c.color.a, c.mask) == (24, 24, 89, None))
    };
    assert!(veil(&r), "the muted member is veiled");
    let first = (r.atlas_revision(), r.glyph_lookups());
    r.reset();
    s.draw(&mut r);
    assert!(veil(&r));
    assert_eq!(
        (r.atlas_revision(), r.glyph_lookups()),
        first,
        "the second frame neither repacks nor asks the map"
    );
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

fn open_menu(s: &mut ChatScene, c: Control) {
    s.event(point(s, c, 10), 0);
    s.event(Event::Secondary, 0);
}
fn entries(s: &ChatScene) -> Vec<Option<menu::Item>> {
    s.channel_entries()
}
fn index_of(s: &ChatScene, item: menu::Item) -> u8 {
    entries(s).iter().position(|e| *e == Some(item)).unwrap() as u8
}

#[test]
fn channel_menu_items_follow_kind_unread_and_permissions() {
    use menu::Item::*;
    let mut s = scene();
    s.unread(vec![0, 4]);
    open_menu(&mut s, Channel(1));
    assert_eq!(
        entries(&s),
        [Some(Read), Some(Mute(false)), None, Some(Settings)]
    );
    s.event(Event::Key(Key::Escape), 0);
    open_menu(&mut s, Voice(0));
    assert!(
        s.shell.channel_menu.is_none(),
        "members have nothing to do on a voice room"
    );
    s.composer_permissions(vec!["manageChannels".into(), "manageServer".into()]);
    open_menu(&mut s, Voice(0));
    assert_eq!(
        entries(&s),
        [
            Some(Invite),
            None,
            Some(Move(1)),
            Some(Move(2)),
            Some(Unfile),
            None,
            Some(Settings),
            Some(Delete)
        ]
    );
    s.event(Event::Key(Key::Escape), 0);
    s.shell.muted.insert("one".into());
    open_menu(&mut s, Channel(0));
    assert_eq!(
        entries(&s)[0],
        Some(Mute(true)),
        "the active channel has nothing to mark read"
    );
}

#[test]
fn developer_mode_adds_copy_id_last_on_channels_and_rooms() {
    use menu::Item::*;
    let mut s = scene();
    open_menu(&mut s, Channel(1));
    assert!(!entries(&s).contains(&Some(CopyId)));
    s.event(Event::Key(Key::Escape), 0);
    s.set_developer_mode(true);
    open_menu(&mut s, Channel(1));
    assert_eq!(&entries(&s)[entries(&s).len() - 2..], [None, Some(CopyId)]);
    s.activate(RailMenu(index_of(&s, CopyId)));
    assert_eq!(s.take_action(), Some(Action::Copy("two".into())));
    // A member's voice room has nothing else, so the ID stands alone.
    open_menu(&mut s, Voice(0));
    assert_eq!(entries(&s), [Some(CopyId)]);
}

#[test]
fn channel_menu_runs_existing_operations() {
    use menu::Item::*;
    let mut s = scene();
    s.composer_permissions(vec!["manageChannels".into()]);
    s.unread(vec![0, 4]);
    open_menu(&mut s, Channel(1));
    s.activate(RailMenu(index_of(&s, Read)));
    assert_eq!(s.take_action(), Some(Action::MarkRead(1)));
    assert!(s.shell.channel_menu.is_none());
    open_menu(&mut s, Channel(1));
    s.activate(RailMenu(index_of(&s, Mute(false))));
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Admin(Request::Notices(admin::notices::Source::Personal, Some(admin::notices::Edit::Mute(id, true)))))) if id == "two"
    ));
    assert!(s.shell.muted.contains("two"), "the bell shows at once");
    assert!(!s.tools.is_open(), "muting opens no dialog");
    let view = admin::notices::View {
        defaults: None,
        channels: vec![(
            s.shell.navigation.as_ref().unwrap().layout.rooms[2].clone(),
            true,
        )],
    };
    s.chat_result(
        0,
        stellarr_client::chat_ops::ResultView::Admin(admin::Panel::Notices(view)),
    );
    assert!(s.shell.muted.contains("two"));
    assert!(!s.tools.is_open(), "a quiet mute leaves no dialog");
    assert!(s.shell.rail_quiet.is_none());
    open_menu(&mut s, Channel(1));
    s.activate(RailMenu(index_of(&s, Mute(true))));
    assert!(!s.shell.muted.contains("two"));
    s.chat_result(0, stellarr_client::chat_ops::ResultView::Error("offline"));
    assert!(
        s.shell.muted.contains("two"),
        "a failed unmute puts the bell back"
    );
    let _ = s.take_action();
    open_menu(&mut s, Channel(1));
    s.activate(RailMenu(index_of(&s, Move(0))));
    let into = Target::Section(Some("a".into()));
    assert_eq!(target(&mut s), Some((2, into)));
    s.tools = Default::default();
    open_menu(&mut s, Channel(1));
    s.activate(RailMenu(index_of(&s, Delete)));
    assert!(s.tools.is_open(), "deleting asks first");
    assert!(s.take_action().is_none());
}

#[test]
fn channel_menu_drops_items_that_lost_their_permission() {
    use menu::Item::*;
    let mut s = scene();
    s.composer_permissions(vec!["manageChannels".into(), "manageServer".into()]);
    open_menu(&mut s, Channel(0));
    let invite = index_of(&s, Invite);
    let delete = index_of(&s, Delete);
    s.composer_permissions(vec![]);
    s.activate(RailMenu(delete));
    assert!(!s.tools.is_open());
    open_menu(&mut s, Channel(0));
    s.composer_permissions(vec!["manageServer".into()]);
    // The same position now holds a different entry, so nothing runs.
    s.activate(RailMenu(invite));
    assert!(s.take_action().is_none() && !s.tools.is_open());
    assert!(s.sheet_target().is_none());
}

#[test]
fn a_quiet_mute_takes_its_answer_before_the_sheet_reads() {
    use crate::chat_ops::sheet::{Pane, Scope};
    use menu::Item::*;
    use stellarr_client::chat_ops::ResultView;
    let mut s = scene();
    open_menu(&mut s, Channel(1));
    s.activate(RailMenu(index_of(&s, Mute(false))));
    assert!(s.take_action().is_some());
    open_menu(&mut s, Channel(1));
    s.activate(RailMenu(index_of(&s, Settings)));
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Admin(Request::Sheet)))
    ));
    // Answers arrive in the order asked: the rail's mute, then the sheet.
    let room = s.shell.navigation.as_ref().unwrap().layout.rooms[2].clone();
    let view = admin::notices::View {
        defaults: None,
        channels: vec![(room, true)],
    };
    s.chat_result(0, ResultView::Admin(admin::Panel::Notices(view)));
    assert!(s.shell.rail_quiet.is_none() && s.shell.muted.contains("two"));
    let context = admin::Context {
        menu: stellarr_client::from_json(
            r#"{"server":{"iconUrl":null,"id":"s","name":"Test","description":"","isPublic":false},
            "channels":[{"sectionId":"b","id":"two","name":"two","topic":"","kind":"text"}],
            "sections":[{"id":"b","name":"b"}],"permissions":[],"user":{"id":"ja"}}"#,
        ),
        roles: vec![],
        members: vec![],
        invites: None,
        bans: None,
        audit: None,
        emoji: None,
        board: None,
        paces: vec![],
    };
    s.chat_result(0, ResultView::Admin(admin::Panel::Sheet(Box::new(context))));
    // The sheet kept its own answer and goes on to read the channel's mute.
    assert_eq!(
        s.sheet_target().map(|t| (t.0, t.1)),
        Some((Scope::Channel("two".into()), Pane::Alerts))
    );
    s.event(Event::Move(2, 2), 0);
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(
            0,
            Op::Admin(Request::Notices(admin::notices::Source::Personal, None))
        ))
    ));
}

#[test]
fn channel_menu_settings_open_the_channel_sheet() {
    use crate::chat_ops::sheet::{Pane, Scope};
    use menu::Item::*;
    // A member gets their own notifications for a text channel.
    let mut s = scene();
    open_menu(&mut s, Channel(1));
    s.activate(RailMenu(index_of(&s, Settings)));
    assert_eq!(
        s.sheet_target().map(|t| (t.0, t.1)),
        Some((Scope::Channel("two".into()), Pane::Alerts))
    );
    // A channel manager starts on the overview, voice rooms included.
    let mut s = scene();
    s.composer_permissions(vec!["manageChannels".into()]);
    open_menu(&mut s, Voice(1));
    s.activate(RailMenu(index_of(&s, Settings)));
    assert_eq!(
        s.sheet_target().map(|t| (t.0, t.1)),
        Some((Scope::Channel("Planowanie".into()), Pane::Room))
    );
}

#[test]
fn channel_menu_keyboard_and_removed_channel() {
    use menu::Item::*;
    let mut s = scene();
    s.focus.focused = Some(Channel(1));
    s.event(Event::Key(Key::Menu), 0);
    let first = entries(&s).iter().position(Option::is_some).unwrap();
    let lit = |s: &ChatScene| s.shell.channel_menu.as_ref().unwrap().cursor;
    assert_eq!((lit(&s), first), (0, 0));
    // Over the rule, and round from the last entry to the first.
    let last = entries(&s).len() - 1;
    s.event(Event::Key(Key::Down), 0);
    assert_eq!(entries(&s)[..2], [Some(Mute(false)), None]);
    assert_eq!(lit(&s), last);
    s.event(Event::Key(Key::Down), 0);
    assert_eq!(lit(&s), 0);
    s.event(Event::Key(Key::Up), 0);
    assert_eq!(lit(&s), last);
    s.event(Event::Key(Key::Escape), 0);
    assert!(s.shell.channel_menu.is_none());
    assert_eq!(s.focus.focused, Some(Channel(1)));
    s.event(Event::Key(Key::Menu), 0);
    assert!(entries(&s).contains(&Some(Mute(false))));
    let mut next = (*s.shell.navigation.as_ref().unwrap().layout).clone();
    next.rooms.retain(|r| r.id != "two");
    s.navigation(Arc::new(next), &["one".into(), "two".into()]);
    assert!(
        s.shell.channel_menu.is_none(),
        "the channel left while its menu was open"
    );
    assert!(s.controls().iter().all(|(c, _)| !matches!(c, RailMenu(_))));
}

#[test]
fn channel_menu_closes_on_a_press_outside_and_leaves_occupants_alone() {
    let mut s = scene();
    open_menu(&mut s, Channel(0));
    assert!(s.shell.channel_menu.is_some());
    s.event(Event::Move(900, 500), 0);
    s.event(Event::Down, 0);
    assert!(s.shell.channel_menu.is_none());
    s.event(Event::Up, 0);
    // The press goes on to what it was made on.
    s.activate(Channel(1));
    open_menu(&mut s, Channel(1));
    for e in [point(&s, Channel(0), 10), Event::Down, Event::Up] {
        s.event(e, 0);
    }
    assert!(s.shell.channel_menu.is_none());
    assert_eq!(s.active, 0);
    // A seat's own menu belongs to the member list.
    s.event(point(&s, Voice(0), 44), 0);
    assert!(matches!(s.focus.hovered, Some(Occupant(0, 0))));
    s.event(Event::Secondary, 0);
    assert!(s.shell.channel_menu.is_none());
}

#[test]
fn a_row_is_lit_for_what_the_room_shows() {
    let mut s = scene();
    s.activate(Voice(0));
    assert!(!s.channel_shown(0) && s.call_shown(0) && !s.call_shown(1));
    // Back at the channel you still sit in the call.
    s.leave_call_view();
    assert!(s.channel_shown(0) && !s.call_shown(0));
}

#[test]
fn row_cog_and_header_invite_follow_permissions() {
    use crate::chat_ops::sheet::{Pane, Scope};
    let mut s = scene();
    s.event(point(&s, Channel(0), 10), 0);
    assert!(
        s.controls()
            .iter()
            .all(|(c, _)| !matches!(c, ChannelCog(_) | Invite))
    );
    let at = |s: &ChatScene, want| {
        let list = s.controls();
        list.into_iter().find(|(c, _)| *c == want).map(|(_, r)| r)
    };
    assert!(at(&s, ThreadList(0)).is_none());
    s.channel_threads(0, thread());
    let edge = at(&s, ThreadList(0)).unwrap();
    s.composer_permissions(vec!["manageChannels".into(), "manageServer".into()]);
    s.event(Event::Move(0, 0), 0);
    assert_eq!(at(&s, ThreadList(0)), Some(edge));
    // The cog takes the row's edge while the pointer is on the row and the
    // toggle makes room, so a pointer that came straight for the toggle is
    // on the cog.
    s.event(Event::Move(edge.x + 10, edge.y + 10), 0);
    assert_eq!(at(&s, ChannelCog(0)), Some(edge));
    let aside = at(&s, ThreadList(0)).unwrap();
    assert_eq!((aside.x, aside.y), (edge.x - 20, edge.y));
    assert_eq!(s.focus.hovered, Some(ChannelCog(0)));
    s.activate(ChannelCog(0));
    assert_eq!(
        s.sheet_target().map(|t| (t.0, t.1)),
        Some((Scope::Channel("one".into()), Pane::Room))
    );
    let _ = s.take_action();
    s.close_server_settings();
    let invite = s
        .controls()
        .into_iter()
        .find(|(c, _)| *c == Invite)
        .unwrap()
        .1;
    let edit = s
        .controls()
        .into_iter()
        .find(|(c, _)| *c == Manage)
        .unwrap()
        .1;
    assert_eq!(invite.x - edit.x, 36);
    // As on the web, managing the server shows the button and opens the
    // invite dialog, which reads the server's links first.
    s.activate(Invite);
    assert_eq!(
        s.sheet_target().map(|t| (t.0, t.1)),
        Some((Scope::Invite, Pane::Room))
    );
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(
            0,
            Op::Moderate(stellarr_client::chat_ops::moderation::Task::Invites)
        ))
    ));
    s.close_server_settings();
    s.composer_permissions(vec!["manageChannels".into(), "createInvite".into()]);
    assert!(s.controls().iter().all(|(c, _)| *c != Invite));
    s.composer_permissions(vec!["manageChannels".into(), "manageServer".into()]);
    // The pencil opens the server's settings on the overview.
    s.tools = Default::default();
    s.activate(Manage);
    assert_eq!(
        s.sheet_target().map(|t| (t.0, t.1)),
        Some((Scope::Server, Pane::Overview))
    );
}

/// A frame of the window at `now`: the opacity of the menu's group while it
/// comes in, and when the window needs its next frame.
fn window_frame(
    window: &mut Surface,
    s: &ChatScene,
    now: u64,
    reduce: Reduce,
) -> (Option<f32>, Option<u64>) {
    window.frame(now, reduce);
    window.reset();
    s.draw(window);
    let group = window.layers().last().map(|l| l.opacity);
    (group, window.next_frame())
}

#[test]
fn the_channel_menu_rises_and_its_highlight_fades() {
    let mut s = scene();
    s.steady_caret();
    let mut window = Surface::recorder(1280, 800);
    let mut frame = |s: &ChatScene, now| window_frame(&mut window, s, now, Reduce::Off);
    // The room and the column of faces come in first.
    frame(&s, 500);
    assert_eq!(frame(&s, 900), (None, None));
    open_menu(&mut s, Channel(1));
    // Not there yet, then half its time gone, then at rest, with its first
    // entry lit.
    assert_eq!(frame(&s, 1000), (None, Some(1000)));
    assert_eq!(frame(&s, 1055), (Some(STANDARD.at(0.5)), Some(1055)));
    assert_eq!(frame(&s, 1110), (None, None));
    let item = s
        .controls()
        .into_iter()
        .find(|(c, _)| *c == RailMenu(2))
        .unwrap()
        .1;
    s.event(Event::Move(item.x + 10, item.y + 5), 1200);
    assert_eq!(frame(&s, 1200), (None, Some(1200)));
    assert_eq!(frame(&s, 1245), (None, Some(1245)));
    assert_eq!(frame(&s, 1290), (None, None));
    // Opened somewhere else it comes in again.
    s.event(Event::Key(Key::Escape), 1300);
    open_menu(&mut s, Channel(0));
    assert_eq!(frame(&s, 1300), (None, Some(1300)));
}

#[test]
fn on_a_phone_the_channel_menu_is_a_sheet_at_the_foot() {
    let mut s = scene();
    s.composer_permissions(vec!["manageChannels".into(), "manageServer".into()]);
    s.resize(420, 720);
    s.activate(Menu);
    open_menu(&mut s, Channel(0));
    let rows = |s: &ChatScene| -> Vec<Rect> {
        let menu = |(c, r)| matches!(c, RailMenu(_)).then_some(r);
        s.controls().into_iter().filter_map(menu).collect()
    };
    let shown = rows(&s);
    // 12 px from the window's edges and 8 more to its entries.
    assert!(shown.iter().all(|r| (r.x, r.width) == (20, 380)));
    let last = shown.last().unwrap();
    assert_eq!(last.y + last.height as i32, 720 - 20);
    assert_eq!(last.height, 44);
    // It goes with the window it was opened in.
    s.resize(420, 300);
    assert!(s.shell.channel_menu.is_none());
    // In a low one the arrows bring what does not fit into view.
    open_menu(&mut s, Channel(0));
    assert_eq!(rows(&s)[0].y, 300 - 12 - 210 + 8);
    s.event(Event::Key(Key::Up), 0);
    let last = *rows(&s).last().unwrap();
    assert_eq!((last.y + last.height as i32, last.height), (288, 44));
}

#[test]
fn reduced_motion_opens_the_channel_menu_at_once() {
    let mut s = scene();
    open_menu(&mut s, Channel(1));
    let mut window = Surface::recorder(1280, 800);
    // Nor does the caret of the field blink on under it.
    let frame = window_frame(&mut window, &s, 20, Reduce::Setting);
    assert_eq!(frame, (None, None));
}

#[test]
#[ignore = "writes rail motion previews to STELLARR_PREVIEW_DIR"]
fn rail_motion_preview() {
    let dir = std::path::PathBuf::from(std::env::var_os("STELLARR_PREVIEW_DIR").unwrap());
    let mut s = scene();
    s.composer_permissions(vec!["manageChannels".into(), "manageServer".into()]);
    s.servers(
        vec!["Test".into(), "Klub Nocny".into(), "Pracownia".into()],
        0,
    );
    s.unread(vec![0, 3]);
    let at = |s: &ChatScene, c: Control| {
        let r = s
            .controls()
            .into_iter()
            .find(|(row, _)| *row == c)
            .unwrap()
            .1;
        Event::Move(r.x + 20, r.y + 12)
    };
    // A row half way into its highlight while the last one leaves.
    let e = at(&s, Channel(0));
    s.event(e, 1000);
    s.tick(1000);
    s.tick(1200);
    let e = at(&s, Channel(1));
    s.event(e, 2000);
    s.tick(2000);
    s.tick(2030);
    shot(&s, &dir, "motion-hover");
    // A server tile half way down onto its edge.
    let e = at(&s, Server(1));
    s.event(e, 3000);
    s.event(Event::Down, 3000);
    s.tick(3000);
    s.tick(3040);
    shot(&s, &dir, "motion-press");
    s.event(Event::Leave, 3100);
    s.focus.pressed = None;
    s.tick(4000);
    // The launcher's tiles rising, the highest first as on the web.
    let e = at(&s, Directory);
    s.event(e, 5000);
    s.tick(5000);
    let mut surface = Surface::new(s.geometry.w, s.geometry.h);
    for now in [5000, 5100] {
        surface.frame(now, Reduce::Off);
        s.draw(&mut surface);
    }
    save(&surface, &dir, "motion-launcher");
    s.event(Event::Leave, 5200);
    s.tick(6000);
    // The channel menu fading in.
    open_menu(&mut s, Channel(1));
    s.tick(7000);
    s.tick(7040);
    shot(&s, &dir, "motion-menu");
    s.event(Event::Key(Key::Escape), 7100);
    s.event(Event::Leave, 7100);
    s.tick(8000);
    // Keyboard focus on a channel row, a caption and a header pill.
    for (target, name) in [
        (Channel(1), "focus-channel"),
        (Group(0), "focus-caption"),
        (Notifications, "focus-header"),
        (Server(1), "focus-server"),
    ] {
        let mut steps = 0;
        while s.focus.focused != Some(target) && steps < 200 {
            s.event(Event::Tab { reverse: false }, 9000);
            steps += 1;
        }
        s.tick(9000);
        shot(&s, &dir, name);
    }
}

#[test]
fn withheld_rooms_leave_the_screen_and_come_back_as_they_were() {
    let ids = ["one".to_owned(), "two".to_owned()];
    let mut s = scene();
    let all = s.shell.navigation.as_ref().unwrap().layout.clone();
    let none = Arc::new(Layout {
        rooms: vec![],
        sections: vec![],
    });
    s.voice.as_mut().unwrap().current = Some(1);
    s.rooms[0].draft.body = "piszę".into();
    s.live.as_mut().unwrap().pending[0] = Some("w drodze".into());
    s.open_channel_panel(1);
    let list = shown(&s);
    // A change may have taken any room. The call's stays, and so does what
    // the viewer wrote.
    s.withhold(none.clone(), &ids);
    assert!(s.shell.order.is_empty() && !s.panel.open);
    assert!(s.rooms[0].messages.is_empty());
    let nav = s.shell.navigation.as_ref().unwrap();
    assert!(nav.layout.rooms.iter().map(|r| &r.id).eq(["Planowanie"]));
    let voice = s.voice.as_ref().unwrap();
    assert_eq!(voice.rooms[voice.current.unwrap()].id, "Planowanie");
    s.withhold(none, &ids);
    // The server says that nothing was taken.
    s.navigation(all.clone(), &ids);
    assert_eq!(shown(&s), list);
    assert_eq!(s.active, 0);
    assert_eq!(s.rooms[0].draft.body, "piszę");
    let pending = |s: &ChatScene| s.live.as_ref().unwrap().pending[0].clone();
    assert_eq!(pending(&s).as_deref(), Some("w drodze"));
    // Or that the open room was: the scene moves off it only then.
    let mut left = (*all).clone();
    left.rooms.retain(|r| r.id != "one");
    s.withhold(
        Arc::new(Layout {
            rooms: vec![],
            sections: vec![],
        }),
        &ids,
    );
    assert_eq!(s.active, 0);
    s.navigation(Arc::new(left), &ids);
    assert_eq!(s.active, 1);
    assert_eq!(pending(&s), None);
}

#[test]
fn a_message_on_its_way_returns_with_its_room_and_goes_with_a_lost_one() {
    use crate::outgoing::tests::{go, has, read, send, tail};
    let ids = ["one".to_owned(), "two".to_owned()];
    let none = Arc::new(Layout {
        rooms: vec![],
        sections: vec![],
    });
    let rows = |landed: bool| {
        let mut rows = vec![Arc::new(has("m0", "emil", 0, "Cześć"))];
        rows.extend(landed.then(|| Arc::new(has("m1", "ja", 1, "Idę!"))));
        rows
    };
    let sending = || {
        let mut s = scene();
        read(&mut s, 0, &rows(false));
        assert!(matches!(send(&mut s, "Idę!"), Some(Action::Send(0, _))));
        assert_eq!(tail(&s, 3), ["Cześć", "Idę!"]);
        s
    };
    let before = scene();
    let all = before.shell.navigation.as_ref().unwrap().layout.clone();
    // The answer comes after the room did, or while it is withheld: the
    // message landed, or it was refused.
    for answer in [None, Some(None), Some(Some("Nie"))] {
        let mut s = sending();
        s.withhold(none.clone(), &ids);
        assert!(s.rooms[0].messages.is_empty());
        if let Some(error) = answer {
            s.finish_send(0, error);
            assert!(s.rooms[0].messages.is_empty());
        }
        s.navigation(all.clone(), &ids);
        read(&mut s, 0, &rows(answer == Some(None)));
        if answer == Some(Some("Nie")) {
            assert_eq!(tail(&s, 3), ["Cześć"]);
            assert_eq!(s.rooms[0].draft.body, "Idę!");
            continue;
        }
        assert_eq!(tail(&s, 3), ["Cześć", "Idę!"]);
        if answer.is_none() {
            assert_eq!(s.rooms[0].draft.body, "Idę!");
            read(&mut s, 0, &rows(true));
            s.finish_send(0, None);
        }
        assert_eq!(tail(&s, 3), ["Cześć", "Idę!"]);
        assert!(s.rooms[0].messages[1].has_id("m1"));
        assert!(s.rooms[0].draft.body.is_empty());
    }
    // The room is lost for good and given back later: nobody waits for the
    // answer any more, so nothing stands there as if it was sent.
    let mut s = sending();
    let mut left = (*all).clone();
    left.rooms.retain(|r| r.id != "one");
    s.navigation(Arc::new(left), &ids);
    s.finish_send(0, Some("Nie"));
    s.navigation(all, &ids);
    go(&mut s, 0);
    read(&mut s, 0, &rows(false));
    assert_eq!(tail(&s, 3), ["Cześć"]);
}
