use super::super::tests::{ADMIN, click, context, full, next, press, rules, scene, scoped, shown};
use super::*;

/// The exceptions of #ogólny as somebody with these permissions sees them.
fn listed(perms: &[&str]) -> ChatScene {
    let mut s = scoped(perms, |s| s.open_channel_settings("c1"));
    click(&mut s, Hit::Nav(Pane::Access));
    next(&mut s);
    let read = Rules::Rules(
        Target::Channel("c1".into()),
        "ogólny".into(),
        full(ADMIN).roles,
        rules(),
    );
    s.chat_result(0, ResultView::Admin(Panel::Access(read)));
    s
}

#[test]
fn role_exceptions_save_inherit_allow_or_deny() {
    let mut s = scoped(ADMIN, |s| s.open_channel_settings("c1"));
    click(&mut s, Hit::Nav(Pane::Access));
    let target = Target::Channel("c1".into());
    assert!(matches!(
        next(&mut s),
        Some(Op::Admin(Request::Access(Access::List(t)))) if t == target
    ));
    s.chat_result(
        0,
        ResultView::Admin(Panel::Access(Rules::Rules(
            target.clone(),
            "ogólny".into(),
            full(ADMIN).roles,
            rules(),
        ))),
    );
    // The owner's role takes no exceptions.
    let (roles, _) = s.sheet.rules.as_ref().unwrap();
    assert!(roles.iter().all(|r| !r.is_owner));
    press(&mut s, |a| matches!(a, Act::Role(id) if id == "r-mod"));
    assert_eq!(s.sheet.form.perms, vec!["sendMessages".to_owned()]);
    assert_eq!(s.sheet.form.deny, vec!["attachFiles".to_owned()]);
    click(&mut s, Hit::Act(Act::Grant("attachFiles", 0)));
    click(&mut s, Hit::Act(Act::Grant("viewChannel", 2)));
    assert!(s.sheet.dirty());
    press(&mut s, |a| *a == Act::SaveGrants);
    let Some(Action::Chat(0, Op::Admin(Request::Access(Access::Save(t, rule))))) = s.take_action()
    else {
        panic!("no exception write")
    };
    assert_eq!(t, target);
    assert_eq!(
        rule.subject,
        Subject::Role {
            role_id: "r-mod".into()
        }
    );
    assert_eq!(
        (rule.allow.clone(), rule.deny.clone()),
        (
            vec!["sendMessages".to_owned()],
            vec!["viewChannel".to_owned()]
        )
    );
    s.chat_result(
        0,
        ResultView::Admin(Panel::Access(Rules::Saved(target.clone(), rule.subject))),
    );
    assert!(s.sheet.saved && !s.sheet.dirty());
    // The role is deleted elsewhere while its exceptions are edited.
    click(&mut s, Hit::Act(Act::Grant("connect", 1)));
    s.sheet.queue.push_back(Wait::List(Pane::Access));
    let mut roles = full(ADMIN).roles;
    roles.retain(|r| r.id != "r-mod");
    s.chat_result(
        0,
        ResultView::Admin(Panel::Access(Rules::Rules(
            target,
            "ogólny".into(),
            roles,
            vec![],
        ))),
    );
    assert_eq!(s.sheet.role, None);
    assert!(!s.sheet.dirty() && !s.sheet.error.is_empty());
}

#[test]
fn the_editor_stays_open_over_a_failed_save() {
    let perms = &["manageChannels", "manageRoles"];
    let mut s = scene(1280, 800, perms, "me");
    assert!(s.open_channel_settings("c1"));
    s.take_action();
    s.chat_result(0, ResultView::Admin(Panel::Sheet(context(perms, &[]))));
    click(&mut s, Hit::Nav(Pane::Access));
    assert!(matches!(
        next(&mut s),
        Some(Op::Admin(Request::Access(Access::List(_))))
    ));
    s.chat_result(
        0,
        ResultView::Admin(Panel::Access(Rules::Rules(
            Target::Channel("c1".into()),
            "ogólny".into(),
            full(ADMIN).roles,
            rules(),
        ))),
    );
    press(&mut s, |a| matches!(a, Act::Role(id) if id == "r-mod"));
    click(&mut s, Hit::Act(Act::Grant("connect", 1)));
    press(&mut s, |a| *a == Act::SaveGrants);
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(
            0,
            Op::Admin(Request::Access(Access::Save(..)))
        ))
    ));
    s.chat_result(0, ResultView::Error("Brak dostępu"));
    assert!(matches!(next(&mut s), Some(Op::Admin(Request::Sheet))));
    s.chat_result(0, ResultView::Admin(Panel::Sheet(context(perms, &[]))));
    assert_eq!(s.sheet.role, Some("r-mod".into()));
    assert!(s.sheet.dirty() && shown(&s).contains(&s.sheet.error));
}

#[test]
fn a_role_opens_from_what_is_saved_and_unsaved_changes_hold_the_sheet() {
    let role = |id: &str| Hit::Act(Act::Role(id.into()));
    let mut s = listed(ADMIN);
    click(&mut s, role("r-mod"));
    click(&mut s, Hit::Act(Act::Grant("connect", 1)));
    // Leaving would lose it: the pane stays and says why under the rows.
    click(&mut s, Hit::Nav(Pane::Room));
    assert_eq!(s.sheet.pane, Pane::Access);
    assert!(shown(&s).contains(web!("settings.unsaved.blockedDetail")));
    press(&mut s, |a| *a == Act::DropGrants);
    assert!(!s.sheet.dirty() && s.sheet.role.is_some());
    // Opening another role starts from what is saved for it.
    click(&mut s, Hit::Act(Act::Grant("connect", 1)));
    click(&mut s, role("r-member"));
    assert!(!s.sheet.dirty() && s.sheet.form.perms.is_empty());
    click(&mut s, role("r-member"));
    assert!(s.sheet.role.is_none());
}

#[test]
fn exceptions_are_only_read_without_a_say_over_roles() {
    let mut s = listed(&["manageChannels"]);
    assert!(shown(&s).contains(web!("settings.permissionOverridesUnsupported")));
    click(&mut s, Hit::Act(Act::Role("r-mod".into())));
    assert!(s.sheet.role.is_none());
}

#[test]
fn a_permissions_answers_are_one_stop_and_arrows_give_another() {
    let mut s = listed(ADMIN);
    press(&mut s, |a| matches!(a, Act::Role(id) if id == "r-mod"));
    let given = |s: &ChatScene| match &s.sheet.focus {
        Some(Hit::Act(Act::Grant(key, n))) => Some((*key, *n)),
        _ => None,
    };
    // Nothing is said of seeing the channel yet.
    s.sheet.focus = Some(Hit::Act(Act::Grant("viewChannel", 0)));
    s.event(Event::Tab { reverse: false }, 0);
    assert!(given(&s).is_some_and(|(key, _)| key != "viewChannel"));
    s.event(Event::Tab { reverse: true }, 0);
    assert_eq!(given(&s), Some(("viewChannel", 0)));
    let holds = |of: &[String]| of.iter().any(|p| p == "viewChannel");
    s.event(Event::Key(Key::Right), 0);
    assert_eq!(given(&s), Some(("viewChannel", 1)));
    assert!(holds(&s.sheet.form.perms));
    s.event(Event::Key(Key::End), 0);
    assert_eq!(given(&s), Some(("viewChannel", 2)));
    assert!(holds(&s.sheet.form.deny) && !holds(&s.sheet.form.perms));
    // Round the end to the first.
    s.event(Event::Key(Key::Down), 0);
    assert_eq!(given(&s), Some(("viewChannel", 0)));
    assert!(!s.sheet.dirty());
}

#[test]
fn a_roles_whole_name_is_read_on_a_phone() {
    let rows = |w: u32, name: &str| {
        let mut s = listed(ADMIN);
        s.resize(w, 800);
        let (roles, _) = s.sheet.rules.as_mut().unwrap();
        roles.iter_mut().find(|r| r.id == "r-mod").unwrap().name = name.into();
        s.draw(&mut Surface::new(w, 800));
        let f = s.sheet_frame();
        let of = |id: &str| f.rect(&Hit::Act(Act::Role(id.into()))).unwrap().0;
        (of("r-mod").y, of("r-member").y)
    };
    let long = "Gospodarze wieczornych rozmów przy ognisku";
    assert_eq!(rows(1280, long), rows(1280, "Moderator"));
    let (short, long) = (rows(420, "Moderator"), rows(420, long));
    // The row is a line taller, with its button still in its middle.
    let (button, next) = (long.0 - short.0, long.1 - short.1);
    assert!((8..=10).contains(&button), "{button}");
    assert!((17..=19).contains(&next), "{next}");
}

/// The first role begins where the page has it: 10 px under a note on lines
/// of 19.5 px, in a card with 20 px inside its edge, or 16 on a phone.
#[test]
fn the_roles_begin_where_the_browser_has_them() {
    for (w, h, down) in [(1280, 800, 70), (420, 720, 85)] {
        let mut s = listed(ADMIN);
        s.resize(w, h);
        let f = s.sheet_frame();
        let card = f.paint.iter().find_map(|p| match p {
            Paint::Card(r) => Some(r.y),
            _ => None,
        });
        let role = f.paint.iter().find_map(|p| match p {
            Paint::Own(r, own) if !own.said().name.is_empty() => Some(r.y),
            _ => None,
        });
        let far = role.unwrap() - card.unwrap();
        assert!((down..=down + 1).contains(&far), "{w}: {far}");
    }
}
