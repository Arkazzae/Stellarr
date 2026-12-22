use super::super::tests::{act, click, opened, shown};
use super::*;

const ROLES: &[&str] = &["manageRoles"];
fn editing(role: &str) -> ChatScene {
    let mut s = opened(1280, 800, ROLES, "me", Pane::Roles);
    click(&mut s, Hit::Act(Act::Role(role.into())));
    s
}
fn saved(s: &mut ChatScene) -> Option<Request> {
    match s.take_action() {
        Some(Action::Chat(0, Op::Admin(request))) => Some(request),
        _ => None,
    }
}

#[test]
fn a_new_role_is_made_at_once_and_opens_to_be_named() {
    let made = || {
        ResultView::Admin(Panel::UpdatedRole(Role {
            id: "r-new".into(),
            name: web!("settings.newRole").into(),
            permissions: vec![],
            color: NEW_COLOR.into(),
            is_owner: false,
            is_system: false,
        }))
    };
    let mut s = opened(1280, 800, ROLES, "me", Pane::Roles);
    click(&mut s, Hit::Act(Act::NewRole));
    let plain = Request::Role(
        None,
        web!("settings.newRole").into(),
        NEW_COLOR.into(),
        vec![],
    );
    assert_eq!(saved(&mut s), Some(plain));
    s.chat_result(0, made());
    assert_eq!(s.sheet.role.as_deref(), Some("r-new"));
    assert_eq!(s.sheet.focus, Some(Hit::Back));
    assert!(!s.sheet.saved && !s.sheet.dirty());

    // One that lands after its pane was left only joins the list.
    let mut s = opened(1280, 800, &["administrator"], "me", Pane::Roles);
    click(&mut s, Hit::Act(Act::NewRole));
    s.take_action();
    click(&mut s, Hit::Nav(Pane::Emoji));
    s.chat_result(0, made());
    assert!(s.sheet.role.is_none());
    click(&mut s, Hit::Nav(Pane::Roles));
    assert!(shown(&s).contains(web!("settings.newRole")));
}

#[test]
fn a_role_is_edited_as_one_draft() {
    let mut s = editing("r-mod");
    click(&mut s, Hit::Field(0));
    s.event(Event::Key(Key::SelectAll), 0);
    s.event(Event::Text("Pomocnik".into()), 0);
    click(&mut s, Hit::Act(Act::Color("#1db954")));
    click(&mut s, Hit::Act(Act::Permission("manageBans")));
    assert!(
        s.take_action().is_none(),
        "nothing is sent before it is saved"
    );
    click(&mut s, Hit::Save);
    assert!(matches!(
        saved(&mut s),
        Some(Request::Role(Some(id), name, color, perms))
            if id == "r-mod" && name == "Pomocnik" && color == "#1db954"
                && perms.contains(&"manageBans".to_owned())
    ));
    // The owner's role is shown and never edited.
    let s = editing("r-owner");
    let edits = |h: &Hit| match h {
        Hit::Field(_) => true,
        Hit::Act(a) => matches!(
            a,
            Act::Permission(_) | Act::Color(_) | Act::OwnColor | Act::DeleteRole(_)
        ),
        _ => false,
    };
    assert!(!s.sheet_frame().targets.iter().any(|(_, h, _)| edits(h)));
}

#[test]
fn any_colour_is_taken_from_the_card() {
    let mut s = editing("r-mod");
    let wheel = Hit::Act(Act::OwnColor);
    click(&mut s, wheel.clone());
    assert!(
        !s.typing(),
        "a key pressed on the square still opens the mic"
    );
    s.event(Event::Tab { reverse: true }, 0);
    assert!(s.typing());
    s.event(Event::Key(Key::SelectAll), 0);
    s.event(Event::Text("#c0a001".into()), 0);
    assert_eq!(s.sheet.form.color, "#c0a001");
    s.event(Event::Key(Key::Escape), 0);
    assert!(s.sheet.colour.is_none() && s.sheet.role.is_some());
    assert!(!s.typing());
    // A press outside closes it and goes on to what it was on.
    click(&mut s, wheel);
    let bans = act(&s, |a| matches!(a, Act::Permission("manageBans")));
    let before = s.sheet.form.perms.len();
    click(&mut s, bans);
    assert!(s.sheet.colour.is_none());
    assert_ne!(s.sheet.form.perms.len(), before);
}

/// The app's own accent is offered, and a new role's colour is another one.
#[test]
fn a_new_roles_colour_is_none_of_those_offered() {
    let mut s = editing("r-mod");
    s.sheet.form.color = NEW_COLOR.into();
    let chosen = |s: &ChatScene| {
        let dots = s.role_colours(false);
        dots.iter().position(|(_, dot)| dot.chosen)
    };
    assert_eq!(chosen(&s), Some(swatches().len()));
    s.sheet.form.color = "#6f65d1".into();
    assert_eq!(chosen(&s), Some(0));
}

#[test]
fn a_new_servers_own_roles_show_their_colour() {
    let white = Some(rgb(255, 255, 255));
    assert_eq!(tint("oklch(1 0 0)"), white);
    assert_eq!(tint("#fff"), white);
    assert_eq!(tint("#1DB954"), Some(rgb(0x1d, 0xb9, 0x54)));
    for other in ["", "red", "#12", "oklch(1 0)", "oklch(1 0 0 1)"] {
        assert_eq!(tint(other), None, "{other}");
    }
}

#[test]
fn everybody_has_the_default_role() {
    let s = opened(1280, 800, ROLES, "me", Pane::Roles);
    let detail = web!("srv.roles.defaultDetail");
    let text = shown(&s);
    assert!(text.contains(&format!("Członek | {detail} | 3")), "{text}");
    assert!(text.contains("Moderator |  | 1"), "{text}");
}

/// In Chrome the head over the roles is 42.19 px tall with the line under it,
/// and a role 56, the line over it among them.
#[test]
fn the_roles_stand_on_the_browsers_rows() {
    let s = opened(1280, 800, ROLES, "me", Pane::Roles);
    let f = s.sheet_frame();
    let of = |id: &str| f.rect(&Hit::Act(Act::Role(id.into()))).unwrap().0;
    let (first, second) = (of("r-owner"), of("r-mod"));
    assert_eq!((second.y - first.y, second.height), (56, 56));
    let card = f.paint.iter().filter_map(|p| match p {
        Paint::Card(r) if r.y < first.y => Some(r.y + 1),
        _ => None,
    });
    assert_eq!(first.y - card.max().unwrap(), 42);
}

/// In Chrome a name that leads another group of permissions stands 2 px under
/// the row before it, which has no line under it, and a phone's switch leaves
/// the words 10 px beside it.
#[test]
fn a_group_of_permissions_begins_right_under_the_last() {
    let mut s = editing("r-mod");
    let f = s.sheet_frame();
    let of = |f: &Frame, key| {
        let r = f.rect(&Hit::Act(Act::Permission(key)));
        r.unwrap().0
    };
    let (talk, events) = (of(&f, "connect"), of(&f, "createEvents"));
    // 100.45 px from one to the other.
    assert!((100..=101).contains(&(events.y - talk.y)));
    let between = |p: &&Paint| matches!(p, Paint::Rule(r) if r.y > talk.y && r.y < events.y);
    assert_eq!(f.paint.iter().filter(between).count(), 0);
    s.resize(420, 720);
    let f = s.sheet_frame();
    let talk = of(&f, "connect");
    let label = f.paint.iter().find_map(|p| match p {
        Paint::Label(r, _) if r.y <= talk.y + 13 && r.y + r.height as i32 > talk.y + 13 => Some(*r),
        _ => None,
    });
    let label = label.unwrap();
    assert_eq!(label.x + label.width as i32 + 10, talk.x);
}

/// Chrome's places under the way back, 32.8 px tall, and a note.
#[test]
fn a_roles_rows_stand_as_in_the_browser() {
    let mut s = opened(1280, 800, ROLES, "me", Pane::Roles);
    click(&mut s, Hit::Act(Act::Role("r-member".into())));
    let f = s.sheet_frame();
    let color = f.paint.iter().find_map(|p| match p {
        Paint::Label(r, l) if l.title() == web!("srv.roles.color") => Some(r.y),
        _ => None,
    });
    assert_eq!(color, Some(338));
}
