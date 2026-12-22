use super::super::tests::{ADMIN, act, click, from_menu, opened, shown};
use super::*;

/// The members' pane with the roles of Kuba's menu open.
fn roles(w: u32, h: u32) -> ChatScene {
    let mut s = opened(w, h, ADMIN, "me", Pane::Members);
    click(&mut s, Hit::Act(kuba()));
    s
}
fn kuba() -> Act {
    Act::RoleMenu("kuba".into())
}
fn lit(s: &ChatScene) -> Option<String> {
    let Some(Hit::Item(i)) = s.sheet.focus else {
        return None;
    };
    Some(s.sheet_frame().menu?.items[i].label.clone())
}

#[test]
fn a_role_is_given_from_the_menu_at_once() {
    let mut s = roles(1280, 800);
    let items = s.sheet_menu_items();
    let ticks: Vec<_> = items.iter().map(|i| (i.label.as_str(), i.chosen)).collect();
    assert_eq!(ticks, [("Moderator", Some(false)), ("Członek", Some(true))]);
    // The role they have already changes nothing.
    click(&mut s, Hit::Item(1));
    assert!(s.sheet.menu.is_none() && s.take_action().is_none());
    from_menu(&mut s, &kuba(), "Moderator");
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Moderate(Task::Assign(user, role)))) if user == "kuba" && role == "r-mod"
    ));
    assert_eq!(s.role_items("kuba")[0].chosen, Some(true), "shown at once");
    // Another role waits for the answer.
    click(&mut s, Hit::Act(kuba()));
    assert!(s.sheet.menu.is_none());
    s.chat_result(0, ResultView::Error("Brak uprawnień."));
    assert!(shown(&s).contains(web!("settings.memberActionFailed")));
}

#[test]
fn an_open_menu_holds_the_input_until_it_closes() {
    let mut s = roles(1280, 800);
    let f = s.sheet_frame();
    assert!(f.hit(f.bar.x + 4, f.bar.y + 4).is_none());
    let (close, _) = f.rect(&Hit::Close).unwrap();
    assert!(f.hit(close.x + 4, close.y + 4).is_none());
    s.event(Event::Key(Key::Escape), 0);
    assert!(s.sheet.open && s.sheet.menu.is_none());
    assert_eq!(s.sheet.focus, Some(Hit::Act(kuba())));
    // A press on what is under it only closes it.
    click(&mut s, Hit::Act(kuba()));
    let at = (close.x + 4, close.y + 4);
    for e in [Event::Move(at.0, at.1), Event::Down, Event::Up] {
        s.event(e, 0);
    }
    assert!(s.sheet.open && s.sheet.menu.is_none());
}

#[test]
fn a_menu_is_walked_by_keys_and_by_typing() {
    let mut s = opened(1280, 800, ADMIN, "me", Pane::Members);
    s.sheet.focus = Some(act(&s, |a| *a == kuba()));
    s.event(Event::Key(Key::Enter), 0);
    assert_eq!(lit(&s).as_deref(), Some("Moderator"));
    s.event(Event::Key(Key::Down), 0);
    s.event(Event::Key(Key::Down), 0);
    assert_eq!(lit(&s).as_deref(), Some("Członek"), "it ends there");
    s.event(Event::Text("m".into()), 0);
    assert_eq!(lit(&s).as_deref(), Some("Moderator"));
    s.event(Event::Tab { reverse: false }, 0);
    assert!(s.sheet.menu.is_some(), "Tab does not walk out of it");
    s.event(Event::Key(Key::Enter), 0);
    assert!(s.sheet.menu.is_none() && s.take_action().is_some());
}

#[test]
fn a_menu_stays_in_the_window_and_scrolls_to_what_is_lit() {
    let mut s = opened(420, 360, ADMIN, "me", Pane::Members);
    let role = s.sheet.context.as_ref().unwrap().roles[1].clone();
    let roles = &mut s.sheet.context.as_mut().unwrap().roles;
    roles.extend((0..20).map(|i| {
        let mut role = role.clone();
        (role.id, role.name) = (format!("r{i}"), format!("Rola {i}"));
        role
    }));
    click(&mut s, Hit::Act(kuba()));
    let card = s.sheet_frame().menu.unwrap().card;
    assert!(card.x >= 0 && card.y >= 0);
    assert!(card.x + card.width as i32 <= 420 && card.y + card.height as i32 <= 360);
    s.event(Event::Key(Key::End), 0);
    let menu = s.sheet_frame().menu.unwrap();
    let last = menu.row(menu.items.len() - 1);
    assert!(last.y >= card.y && last.y + last.height as i32 <= card.y + card.height as i32);
}

/// `.ui-menu-item`: 6 px over a line that leaves none over its letters.
#[test]
fn the_words_of_a_menu_stand_where_the_webs_do() {
    let s = roles(1280, 800);
    let mut window = Surface::new(1280, 800);
    window.frame(0, stellarr_ui::motion::Reduce::Setting);
    s.draw_sheet_menu(&mut window, &s.sheet_frame());
    let menu = s.sheet_frame().menu.unwrap();
    let (r, item) = (menu.row(0), &menu.items[0]);
    assert_eq!(item.label, "Moderator");
    let from = r.x + item.indent() as i32;
    let inked = |y: &i32| {
        let row = (from..from + 60).map(|x| ((r.y + y) * 1280 + x) as usize * 4);
        row.filter(|i| window.pixels()[*i] > 128).count() > 5
    };
    assert_eq!((0..r.height as i32).rfind(inked), Some(6 + 14 - 1));
}

#[test]
fn a_menu_goes_the_way_it_came() {
    use stellarr_ui::motion::{EASE, Reduce};
    let mut s = opened(1280, 800, ADMIN, "me", Pane::Members);
    let mut window = Surface::recorder(1280, 800);
    let mut frame = |s: &ChatScene, now, reduce| {
        window.frame(now, reduce);
        window.reset();
        s.draw_sheet_menu(&mut window, &s.sheet_frame());
        let layer = window.layers().first();
        // How opaque and how large it is, and whether there is any of it.
        let pose = layer.map(|l| (l.opacity, l.back[0]));
        (pose, !window.commands().is_empty(), window.next_frame())
    };
    let half = EASE.at(0.5);
    assert_eq!(frame(&s, 0, Reduce::Off), (None, false, None));
    click(&mut s, Hit::Act(kuba()));
    frame(&s, 1000, Reduce::Off);
    let (pose, there, _) = frame(&s, 1075, Reduce::Off);
    assert!(there && pose.is_some_and(|p| p.0 == half && p.1 > 1.));
    assert_eq!(frame(&s, 1150, Reduce::Off), (None, true, None));
    s.event(Event::Key(Key::Escape), 1200);
    assert!(s.sheet.menu.is_none(), "closed at once for all but the eye");
    assert!(frame(&s, 1200, Reduce::Off).1);
    let (pose, there, _) = frame(&s, 1275, Reduce::Off);
    assert!(there && pose.is_some_and(|p| (p.0 - (1. - half)).abs() < 1e-3 && p.1 > 1.));
    assert_eq!(frame(&s, 1350, Reduce::Off), (None, false, None));
    // The app's own switch shows neither way.
    click(&mut s, Hit::Act(kuba()));
    assert_eq!(frame(&s, 2000, Reduce::Setting), (None, true, None));
    s.event(Event::Key(Key::Escape), 2010);
    assert!(!frame(&s, 2010, Reduce::Setting).1);
}

#[test]
fn a_reader_hears_whose_menu_it_is_and_what_is_in_it() {
    use crate::accessibility::Snapshot;
    use accesskit::Role;
    let names = |s: &ChatScene, role: Role| -> Vec<String> {
        let tree = Snapshot::new(1., None, Some(s));
        let nodes = tree.items.iter().filter(|i| i.node.role() == role);
        nodes
            .filter_map(|i| i.node.label().map(str::to_owned))
            .collect()
    };
    let mut s = opened(1280, 800, ADMIN, "me", Pane::Members);
    let buttons = names(&s, Role::Button);
    let role = language::filled(
        web_form!("srv.members.role"),
        &[("name", "Kuba"), ("role", "Członek")],
    );
    let more = language::filled(web_form!("srv.members.more"), &[("name", "Kuba")]);
    assert!(
        buttons.contains(&role) && buttons.contains(&more),
        "{buttons:?}"
    );
    click(&mut s, Hit::Act(kuba()));
    assert_eq!(names(&s, Role::MenuItemRadio), ["Moderator", "Członek"]);
    assert!(names(&s, Role::Button).is_empty());
}
