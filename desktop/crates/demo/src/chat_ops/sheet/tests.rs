use super::*;
use panes::{Block, Control};
use sorting::Sort;
use stellarr_client::chat_ops::admin::order::{self, Target as Move};
use stellarr_client::chat_ops::admin::{Server, bots};
use stellarr_client::from_json;

pub(super) const MEMBER: &[&str] = &["viewChannel", "sendMessages", "createInvite"];
const MODERATOR: &[&str] = &[
    "viewChannel",
    "moderateMembers",
    "manageBans",
    "viewAuditLog",
];
pub(super) const ADMIN: &[&str] = &["administrator"];

pub(super) fn context(perms: &[&str], roles: &[&str]) -> Box<Context> {
    let perms = perms
        .iter()
        .map(|p| format!("\"{p}\""))
        .collect::<Vec<_>>()
        .join(",");
    let role = |id: &str, name: &str, color: &str, owner: bool, system: bool| {
        format!(
            r#"{{"id":"{id}","name":"{name}","permissions":["viewChannel"],"color":"{color}","isOwner":{owner},"isSystem":{system}}}"#
        )
    };
    let all = [
        role("r-owner", "Właściciel", "#e5484d", true, true),
        role("r-mod", "Moderator", "#1a9fff", false, false),
        role("r-member", "Członek", "#8b7cf6", false, true),
    ];
    let roles: Vec<_> = all
        .iter()
        .filter(|r| roles.iter().any(|id| r.contains(&format!("\"{id}\""))))
        .cloned()
        .collect();
    Box::new(Context {
        menu: from_json(&format!(
            r#"{{"server":{{"iconUrl":null,"id":"s","name":"Ognisko","description":"Przy ogniu","isPublic":false}},
            "channels":[{{"id":"c1","name":"ogólny","topic":"Rozmowy","kind":"text"}},
                        {{"sectionId":"g1","id":"c2","name":"Przy ognisku","topic":"","kind":"voice"}}],
            "sections":[{{"id":"g1","name":"Głosowe"}}],"permissions":[{perms}],"user":{{"id":"me"}}}}"#
        )),
        roles: from_json(&format!("[{}]", roles.join(","))),
        members: from_json(
            r#"[{"user":{"id":"owner","displayName":"Ola"},"roleId":"r-owner","joinedAt":"2026-01-02T10:00:00Z","roleIds":["r-owner"]},
                {"user":{"id":"me","displayName":"Ja"},"roleId":"r-mod","roleIds":["r-mod"]},
                {"user":{"id":"kuba","displayName":"Kuba"},"roleId":"r-member","roleIds":["r-member"]}]"#,
        ),
        invites: Some(from_json(
            r#"[{"id":"i1","url":"https://stellarr.test/invite/abc","uses":2,"maxUses":25,"createdByName":"Ola","expiresAt":null}]"#,
        )),
        bans: Some(from_json(
            r#"[{"userId":"zed","displayName":"Zed","bannedByName":"Ola","bannedAt":"2026-01-02T10:00:00Z","reason":"spam"}]"#,
        )),
        audit: Some(from_json(
            r#"[{"id":"a1","at":"2026-12-01T10:00:00Z","summary":"Zmieniono nazwę serwera","actor":{"id":"owner","displayName":"Ola"}}]"#,
        )),
        emoji: Some(from_json(r#"[{"id":"e1","shortcode":"party_frog"}]"#)),
        board: Some(from_json(
            r#"{"sounds":[{"id":"b1","name":"Brawa","glyph":"👏","url":"/assets/a","durationSeconds":2.0,"trimStartSeconds":0.0,"trimEndSeconds":1.5}],
                "settings":{"everyoneCanPlay":true,"rateLimited":false},"canManage":true,"canPlay":true}"#,
        )),
        paces: from_json(r#"[{"id":"c1","slowModeSeconds":30}]"#),
    })
}
pub(super) fn full(perms: &[&str]) -> Box<Context> {
    context(perms, &["r-owner", "r-mod", "r-member"])
}
pub(super) fn scene(w: u32, h: u32, perms: &[&str], me: &str) -> ChatScene {
    let mut s = ChatScene::connected(w, h, "Ognisko".into(), "Ja".into(), vec!["ogólny".into()]);
    s.me_id(me.into());
    s.composer_permissions(perms.iter().map(|p| (*p).to_owned()).collect());
    s
}
pub(super) fn opened(w: u32, h: u32, perms: &[&str], me: &str, pane: Pane) -> ChatScene {
    let mut s = scene(w, h, perms, me);
    assert!(s.open_server_settings(pane));
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Admin(Request::Sheet)))
    ));
    s.chat_result(0, ResultView::Admin(Panel::Sheet(full(perms))));
    // The owner's panes read their own list next.
    if s.sheet.pane == Pane::Webhooks {
        assert!(matches!(
            s.take_action(),
            Some(Action::Chat(
                0,
                Op::Admin(Request::Webhooks(webhooks::Action::List))
            ))
        ));
        s.chat_result(0, hooks_listed(1));
    }
    if s.sheet.pane == Pane::Bots {
        assert!(bot_sent(&mut s).is_some());
        s.chat_result(0, catalogue(false, false));
    }
    assert!(s.take_action().is_none());
    s
}
pub(super) fn bot_sent(s: &mut ChatScene) -> Option<bots::Action> {
    match s.take_action() {
        Some(Action::Chat(0, Op::Admin(Request::Bots(a)))) => Some(a),
        _ => None,
    }
}
/// Two bots: one to install, and one installed on #ogólny whose newer
/// revision and new operator wait to be accepted.
pub(super) fn catalogue(kostka: bool, pogoda: bool) -> ResultView {
    let app = |id: &str, name: &str, operator: &str, version: &str| {
        format!(
            r#"{{"id":"{id}","slug":"{id}","name":"{name}","description":"Opis {name}","author":{{"name":"Ola","url":"https://ola.test"}},
                "operator":{{"name":"{operator}","url":"https://op.test"}},"version":"{version}","enabled":true,"online":true,
                "commands":[{{"name":"rzuc","description":"Rzuca kostką","options":[{{"name":"scianki","description":"Ile ścianek","type":"integer","required":false}}]}}]}}"#
        )
    };
    let kostka = format!(
        r#"{{"app":{},"installation":{}}}"#,
        app("kostka", "Kostka", "Ola", "1.0"),
        if kostka {
            r#"{"id":"i1","channelIds":["c1"],"version":"1.0","operator":{"name":"Ola","url":"https://op.test"},"state":"active","pending":null}"#
        } else {
            "null"
        }
    );
    let pogoda = format!(
        r#"{{"app":{},"installation":{}}}"#,
        app("pogoda", "Pogoda", "Nowy", "2.0"),
        if pogoda {
            r#"{"id":"i2","channelIds":["c1"],"version":"1.0","operator":{"name":"Stary","url":"https://op.test"},"state":"active",
               "pending":{"version":"2.0","difference":{"kind":"revision","changes":[{"what":"command.added","command":"prognoza","option":null}]},"expiresAt":"2027-01-01T00:00:00Z"}}"#
        } else {
            "null"
        }
    );
    ResultView::Admin(Panel::Bots(Arc::new(bots::Catalogue {
        server: "s".into(),
        name: "Ognisko".into(),
        channels: vec![("c1".into(), "ogólny".into())],
        bots: from_json(&format!("[{kostka},{pogoda}]")),
    })))
}
pub(super) fn hooks_listed(n: usize) -> ResultView {
    let hooks: Vec<_> = [("h1", "Testy"), ("h2", "Deploy")][..n]
        .iter()
        .map(|(id, name)| {
            format!(
                r#"{{"id":"{id}","name":"{name}","channelId":"c1","createdAt":"2026-12-01T10:00:00Z","rotatedAt":null}}"#
            )
        })
        .collect();
    ResultView::Admin(Panel::Webhooks(webhooks::View::List(
        from_json(&format!(
            r#"{{"webhooks":[{}],"enabled":true,"limit":2}}"#,
            hooks.join(",")
        )),
        vec![full(ADMIN).menu.channels[0].clone()],
    )))
}
/// Everything the pane says, to check what is and is not on screen.
pub(super) fn shown(s: &ChatScene) -> String {
    let mut out = String::new();
    for b in s.blocks() {
        let b = match b {
            Block::Sorted(_, row) => *row,
            b => b,
        };
        match b {
            Block::Section(t) | Block::Marked(_, _, t) | Block::Note(t) | Block::Alert(t) => {
                out += &t
            }
            Block::Counted(t, n) => out += &format!("{t} {n}"),
            Block::Row(t, d, c) => {
                out += &t;
                out += &d;
                if let Control::Choice(_, v) = c {
                    out += &v
                }
            }
            Block::Item { title, detail, .. } => {
                out += &title;
                out += &detail
            }
            Block::Own(piece) | Block::Loose(piece) => out += &piece.words(),
            _ => {}
        }
        out.push('\n');
    }
    out
}
/// Scrolls a target into view the way a person would, then clicks it.
pub(super) fn click(s: &mut ChatScene, hit: Hit) {
    let f = s.sheet_frame();
    let (r, scrolls) = f.rect(&hit).unwrap_or_else(|| panic!("no target {hit:?}"));
    if scrolls {
        let (b, cx) = (f.body, f.body.x + f.body.width as i32 / 2);
        s.event(Event::Move(cx, b.y + 4), 0);
        let middle = b.y + b.height as i32 / 3;
        s.event(
            Event::Scroll(i64::from(r.y + r.height as i32 / 2 - middle)),
            0,
        );
    }
    let (r, _) = s.sheet_frame().rect(&hit).unwrap();
    let (x, y) = (r.x + r.width as i32 / 2, r.y + r.height as i32 / 2);
    s.event(Event::Move(x, y), 0);
    s.event(Event::Down, 0);
    s.event(Event::Up, 0);
}
pub(super) fn press(s: &mut ChatScene, f: impl Fn(&Act) -> bool) {
    let hit = act(s, f);
    click(s, hit)
}
pub(super) fn act(s: &ChatScene, f: impl Fn(&Act) -> bool) -> Hit {
    s.sheet_frame()
        .targets
        .iter()
        .find_map(|(_, h, _)| matches!(h, Hit::Act(a) if f(a)).then(|| h.clone()))
        .expect("action on screen")
}
/// Opens the menu of a control and presses one of its items.
pub(super) fn from_menu(s: &mut ChatScene, control: &Act, item: &str) {
    click(s, Hit::Act(control.clone()));
    let menu = s.sheet_frame().menu.expect("an open menu");
    let at = menu.items.iter().position(|i| i.label == item);
    click(s, Hit::Item(at.expect("the item")));
}
/// Opens the list of a picked value and takes an option with the keyboard.
pub(super) fn choose(s: &mut ChatScene, slot: usize, f: impl Fn(&picks::Picked) -> bool) {
    click(s, Hit::Act(Act::Pick(slot)));
    assert_eq!(s.open_pick().map(|p| p.0), Some(slot));
    let at = s.pick_options(slot).iter().position(f).expect("an option");
    s.event(Event::Key(Key::Home), 0);
    for _ in 0..at {
        s.event(Event::Key(Key::Down), 0);
    }
    s.event(Event::Key(Key::Enter), 0);
    assert!(s.open_pick().is_none());
}
pub(super) fn typed(s: &mut ChatScene, field: Hit, text: &str) {
    click(s, field);
    s.event(Event::Key(Key::SelectAll), 0);
    s.event(Event::Text(text.into()), 0);
}

#[test]
fn ordinary_member_gets_no_dialog() {
    let mut s = scene(1280, 800, MEMBER, "kuba");
    assert!(!s.can_open_server_settings());
    assert!(!s.open_server_settings(Pane::Invites));
    assert!(!s.sheet.open);
    // Nothing opens in its place, as on the web.
    s.open_admin();
    assert!(!s.sheet.open);
    assert!(!s.tools.is_open());
    assert!(s.take_action().is_none());
}

#[test]
fn navigation_offers_only_usable_panes_in_web_order() {
    use Pane::*;
    let s = opened(1280, 800, MODERATOR, "me", Overview);
    assert_eq!(s.offered(), [Members, Bans, Audit]);
    assert_eq!(s.sheet.pane, Members);
    let tabs: Vec<_> = s.sheet_frame().tabs.iter().map(|t| t.1).collect();
    assert_eq!(tabs, [Members, Bans, Audit]);
    assert!(s.sheet_frame().rect(&Hit::Delete).is_none());

    let s = opened(1280, 800, &["manageChannels"], "me", Overview);
    assert_eq!(s.offered(), [Channels]);

    let s = opened(1280, 800, ADMIN, "me", Overview);
    assert_eq!(
        s.offered(),
        [
            Overview, Channels, Emoji, Sounds, Members, Roles, Invites, Bans, Audit
        ]
    );
    assert!(s.sheet_frame().rect(&Hit::Delete).is_none());

    let s = opened(1280, 800, ADMIN, "owner", Webhooks);
    assert_eq!(s.offered(), Pane::ALL);
    assert_eq!(
        s.sheet.pane, Webhooks,
        "owner-only pane opens once ownership is known"
    );
    assert!(s.sheet_frame().rect(&Hit::Delete).is_some());
}

#[test]
fn one_read_fills_every_list() {
    let mut s = opened(1280, 800, ADMIN, "owner", Pane::Overview);
    for pane in [
        Pane::Invites,
        Pane::Bans,
        Pane::Audit,
        Pane::Emoji,
        Pane::Sounds,
    ] {
        click(&mut s, Hit::Nav(pane));
        assert_eq!(s.sheet.pane, pane);
        if pane == Pane::Audit {
            // It grows while the sheet is open, so it is read again.
            assert!(s.take_action().is_some());
            s.chat_result(0, ResultView::Error("Brak połączenia."));
            assert!(s.sheet.error.is_empty());
        }
        assert!(s.take_action().is_none(), "{pane:?} asked again");
    }
    assert_eq!(s.sheet.invites.as_ref().unwrap().len(), 1);
    assert_eq!(
        s.sheet.audit.as_ref().unwrap()[0].summary,
        "Zmieniono nazwę serwera"
    );
    // A list the read left out is asked for once.
    let mut c = full(ADMIN);
    c.bans = None;
    s.sheet_send(Wait::Load, Op::Admin(Request::Sheet));
    s.flush_sheet();
    s.take_action();
    s.chat_result(0, ResultView::Admin(Panel::Sheet(c)));
    click(&mut s, Hit::Nav(Pane::Bans));
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Moderate(Task::Bans)))
    ));
    s.event(Event::Move(1, 1), 0);
    assert!(s.take_action().is_none());
}

#[test]
fn unsaved_draft_holds_navigation_and_closing() {
    let mut s = opened(1280, 800, ADMIN, "me", Pane::Overview);
    typed(&mut s, Hit::Field(0), "Nowa nazwa");
    assert!(s.sheet.dirty());
    assert!(s.sheet_frame().save.is_some());
    click(&mut s, Hit::Nav(Pane::Roles));
    assert_eq!(s.sheet.pane, Pane::Overview);
    assert!(s.sheet.blocked);
    s.event(Event::Key(Key::Escape), 0);
    assert!(s.sheet.open);
    assert_eq!(s.sheet.nudges, 2);
    click(&mut s, Hit::Reset);
    assert!(!s.sheet.dirty() && !s.sheet.blocked);
    assert_eq!(s.sheet.nudges, 0);
    assert_eq!(s.sheet.form.value(0), "Ognisko");
    s.event(Event::Key(Key::Escape), 0);
    assert!(!s.sheet.open);
}

#[test]
fn saving_the_profile_renames_the_server() {
    let mut s = opened(1280, 800, ADMIN, "me", Pane::Overview);
    typed(&mut s, Hit::Field(0), "Nowa nazwa");
    click(&mut s, Hit::Save);
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Admin(Request::Server(name, about)))) if name == "Nowa nazwa" && about == "Przy ogniu"
    ));
    let server: Server = from_json(
        r#"{"iconUrl":null,"id":"s","name":"Nowa nazwa","description":"Przy ogniu","isPublic":false}"#,
    );
    s.chat_result(0, ResultView::Admin(Panel::UpdatedServer(server)));
    assert!(s.sheet.saved && !s.sheet.dirty());
    assert_eq!(s.live.as_ref().unwrap().server, "Nowa nazwa");
    // "Saved" says so for a moment, and then the bar goes.
    assert!(!s.settings_tick(10) && s.sheet_frame().save.is_some());
    assert_eq!(s.settings_deadline(), Some(1510));
    assert!(s.settings_tick(1510) && s.sheet_frame().save.is_none());
    // An empty name never leaves the dialog.
    typed(&mut s, Hit::Field(0), " ");
    assert!(s.sheet_frame().rect(&Hit::Save).is_none());
    s.event(Event::Key(Key::Enter), 0);
    assert!(s.take_action().is_none());
    assert!(!s.sheet.error.is_empty());
}

#[test]
fn visibility_switch_writes_at_once() {
    let mut s = opened(1280, 800, ADMIN, "me", Pane::Overview);
    let hit = act(&s, |a| matches!(a, Act::Public(true)));
    click(&mut s, hit);
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Admin(Request::Visibility(true))))
    ));
}

#[test]
fn losing_a_permission_moves_or_closes_the_sheet() {
    let mut s = opened(
        1280,
        800,
        &["manageRoles", "viewAuditLog"],
        "me",
        Pane::Roles,
    );
    let edit = act(&s, |a| matches!(a, Act::Role(id) if id == "r-mod"));
    click(&mut s, edit);
    assert_eq!(s.sheet.role, Some("r-mod".into()));
    typed(&mut s, Hit::Field(0), "Straż");
    assert!(s.sheet.dirty());
    s.composer_permissions(vec!["viewAuditLog".into()]);
    assert_eq!(s.sheet.pane, Pane::Audit);
    assert!(s.sheet.role.is_none() && !s.sheet.dirty());
    assert!(s.sheet.error.contains("Niezapisane") || s.sheet.error.contains("Unsaved"));
    s.composer_permissions(vec![]);
    assert!(!s.sheet.open);
    assert!(!s.live.as_ref().unwrap().notice.is_empty());
}

#[test]
fn role_deleted_elsewhere_closes_its_editor() {
    let mut s = opened(1280, 800, &["manageRoles"], "me", Pane::Roles);
    let edit = act(&s, |a| matches!(a, Act::Role(id) if id == "r-mod"));
    click(&mut s, edit);
    typed(&mut s, Hit::Field(0), "Straż");
    click(&mut s, Hit::Save);
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Admin(Request::Role(Some(id), name, _, _)))) if id == "r-mod" && name == "Straż"
    ));
    s.chat_result(0, ResultView::Error("Nie znaleziono."));
    assert!(!s.sheet.error.is_empty());
    s.event(Event::Move(2, 2), 0);
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Admin(Request::Sheet)))
    ));
    s.chat_result(
        0,
        ResultView::Admin(Panel::Sheet(context(
            &["manageRoles"],
            &["r-owner", "r-member"],
        ))),
    );
    assert!(s.sheet.role.is_none());
    assert!(!s.sheet.dirty());
    assert!(s.sheet.error.contains("usunięto") || s.sheet.error.contains("deleted"));
}

#[test]
fn members_pane_offers_what_each_permission_allows() {
    let menus = |s: &ChatScene| -> Vec<Act> {
        let acts = s
            .sheet_frame()
            .targets
            .into_iter()
            .filter_map(|t| match t.1 {
                Hit::Act(a @ (Act::RoleMenu(_) | Act::MemberMenu(_))) => Some(a),
                _ => None,
            });
        acts.collect()
    };
    // Nobody acts on the owner or on themselves.
    let (role, more) = (Act::RoleMenu("kuba".into()), Act::MemberMenu("kuba".into()));
    let (kick, ban) = (web!("common.kickFromServer"), web!("common.ban"));
    for (perms, open, offered) in [
        (MODERATOR, vec![more.clone()], vec![kick, ban]),
        (&["manageBans"], vec![more.clone()], vec![ban]),
        (&["manageMembers"], vec![role.clone()], vec![]),
        (ADMIN, vec![role, more], vec![kick, ban]),
    ] {
        let s = opened(1280, 800, perms, "me", Pane::Members);
        assert_eq!(menus(&s), open);
        let items = s.member_items("kuba");
        let items: Vec<_> = items.iter().map(|i| i.label.as_str()).collect();
        assert_eq!(items, offered);
        let assigns = s.can("manageMembers");
        assert_eq!(
            shown(&s).contains(web!("settings.membersUnsupported")),
            !assigns
        );
    }
}

#[test]
fn members_are_found_by_name() {
    let mut s = opened(1280, 800, ADMIN, "owner", Pane::Members);
    let joined = stellarr_client::chat_ops::agenda::clock::short_date("2026-01-02T10:00:00Z");
    assert!(shown(&s).contains(&joined));
    typed(&mut s, Hit::Query, " KUB ");
    let text = shown(&s);
    assert!(text.contains("Kuba") && !text.contains("Ola"));
    typed(&mut s, Hit::Query, "nikt");
    assert!(shown(&s).contains(web!("srv.members.none")));
    // The next pane starts with nothing searched for.
    click(&mut s, Hit::Nav(Pane::Bans));
    click(&mut s, Hit::Nav(Pane::Members));
    assert!(shown(&s).contains("Ola"));
}

#[test]
fn removals_wait_for_confirmation() {
    let mut s = opened(1280, 800, MODERATOR, "me", Pane::Members);
    from_menu(
        &mut s,
        &Act::MemberMenu("kuba".into()),
        web!("common.kickFromServer"),
    );
    assert!(s.sheet.confirm.is_some());
    assert!(s.take_action().is_none());
    // The question takes all of the window back, the sheet with it.
    let mut surface = Surface::recorder(1280, 800);
    s.paint_server_sheet(&mut surface);
    let behind: Vec<_> = (surface.backdrops().iter())
        .map(|b| (b.sigma, b.rect))
        .collect();
    let window = Rect::new(0, 0, 1280, 800);
    assert_eq!(behind, [(12., window), (8., window)]);
    click(&mut s, Hit::No);
    assert!(s.sheet.confirm.is_none());
    from_menu(&mut s, &Act::MemberMenu("kuba".into()), web!("common.ban"));
    typed(&mut s, Hit::Typed, "spam");
    click(&mut s, Hit::Yes);
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Moderate(Task::Ban(id, reason)))) if id == "kuba" && reason == "spam"
    ));
    assert!(
        !s.sheet
            .context
            .as_ref()
            .unwrap()
            .members
            .iter()
            .any(|m| m.user.id == "kuba"),
        "shown at once"
    );
    // A refused write reads the server again, which brings the member back.
    s.chat_result(0, ResultView::Error("Brak uprawnień."));
    s.event(Event::Move(2, 2), 0);
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Admin(Request::Sheet)))
    ));
    s.chat_result(0, ResultView::Admin(Panel::Sheet(full(MODERATOR))));
    assert!(
        s.sheet
            .context
            .as_ref()
            .unwrap()
            .members
            .iter()
            .any(|m| m.user.id == "kuba")
    );

    click(&mut s, Hit::Nav(Pane::Bans));
    click(&mut s, Hit::Act(Act::Unban("zed".into(), "Zed".into())));
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Moderate(Task::Unban(id)))) if id == "zed"
    ));
}

#[test]
fn a_servers_icon_is_framed_before_it_is_sent() {
    use crate::crop::tests::{File, read};
    let mut s = opened(1280, 800, ADMIN, "me", Pane::Overview);
    let pick = |s: &mut ChatScene| {
        press(s, |a| matches!(a, Act::PickIcon));
        assert_eq!(s.take_action(), Some(Action::BrowseImage));
    };
    pick(&mut s);
    s.image_selected("icon.svg".into(), || {});
    assert_eq!(s.sheet.error, web!("avatar.format"));
    pick(&mut s);
    let file = File::picture(90, 60);
    let path = file.0.clone();
    read(&mut s, |s, wake| s.image_selected(path, wake));
    assert!(s.sheet.error.is_empty() && s.sheet.confirm.is_none());
    // The card holds the input over the sheet, for a reader too.
    let names = |s: &ChatScene| {
        let tree = crate::accessibility::Snapshot::new(1., None, Some(s));
        let first = tree.items.first().and_then(|i| i.node.label());
        first.map(str::to_owned)
    };
    assert_eq!(names(&s).as_deref(), Some(web!("avatar.crop")));
    s.event(Event::Tab { reverse: true }, 0);
    s.event(Event::Key(Key::Enter), 0);
    let Some(Action::Chat(0, Op::Tagged(tag, op))) = s.take_action() else {
        panic!("nothing was sent")
    };
    use assets::Place::Icon;
    assert!(matches!(*op, Op::Admin(Request::Framed(Icon, _))));
    let view = ResultView::Admin(Panel::Icon("/assets/new".into()));
    s.chat_result(0, ResultView::Tagged(tag, Box::new(view)));
    let menu = &s.sheet.context.as_ref().unwrap().menu;
    assert_eq!(menu.server.icon_url.as_deref(), Some("/assets/new"));
    assert!(s.sheet.open && names(&s).as_deref() != Some(web!("avatar.crop")));
}

#[test]
fn requests_wait_for_a_free_action_slot() {
    let mut s = opened(1280, 800, ADMIN, "me", Pane::Invites);
    s.sheet_act(Act::Copy("x".into()));
    s.sheet_act(Act::CreateInvite);
    s.flush_sheet();
    assert_eq!(s.take_action(), Some(Action::Copy("x".into())));
    assert!(s.sheet.queue.is_empty(), "nothing counted as sent");
    s.event(Event::Move(2, 2), 0);
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Moderate(Task::CreateInvite)))
    ));
    assert_eq!(s.sheet.queue.len(), 1);
    // Answers for other connections or the list dialogs pass by.
    assert!(s.sheet_result(3, ResultView::Done).is_some());
    s.chat_result(
        0,
        ResultView::Moderated(Moderated::Created(from_json(
            r#"{"id":"i2","url":"https://stellarr.test/i/new","uses":0,"createdByName":"Ja","expiresAt":null}"#,
        ))),
    );
    assert_eq!(s.sheet.invites.as_ref().unwrap()[0].id, "i2");
    assert!(s.sheet.queue.is_empty());
}

#[test]
fn layouts_fit_narrow_and_wide_windows() {
    for (w, h) in [(320, 640), (680, 760), (1280, 800)] {
        let mut s = opened(w, h, ADMIN, "owner", Pane::Overview);
        let f = s.sheet_frame();
        assert_eq!(f.full, w < 768, "{w}");
        assert!(f.dialog.x >= 0 && f.dialog.x + f.dialog.width as i32 <= w as i32);
        let close = f.rect(&Hit::Close).unwrap().0;
        assert!(close.width >= if w < 768 { 44 } else { 36 });
        for pane in s.offered() {
            s.sheet.pane = pane;
            let f = s.sheet_frame();
            for (r, hit, scrolls) in &f.targets {
                assert!(
                    !*scrolls
                        || (r.x >= f.main.x
                            && r.x + r.width as i32 <= f.main.x + f.main.width as i32),
                    "{w} {pane:?} {hit:?}"
                );
            }
            let mut surface = Surface::new(w, h);
            s.draw(&mut surface);
        }
        if w < 768 {
            // The strip scrolls the chosen tab into view.
            click(&mut s, Hit::Nav(Pane::Overview));
            s.sheet_activate(Hit::Nav(Pane::Bots));
            let f = s.sheet_frame();
            let tab = f.tabs.iter().find(|t| t.1 == Pane::Bots).unwrap().0;
            assert!(tab.x + tab.width as i32 <= w as i32, "{w}");
        }
    }
}

#[test]
fn each_scrollbar_of_a_low_window_drags_its_own_part() {
    use crate::settings_frame::Scroller;
    let mut s = opened(1280, 420, ADMIN, "owner", Pane::Overview);
    let drag = |s: &mut ChatScene, what| {
        let f = s.sheet_frame();
        let bar = f.scroll_bar(what, s.sheet.scroll).expect("a scrollbar");
        let thumb = bar.thumb();
        let (x, y) = (thumb.x + 4, thumb.y + 6);
        s.event(Event::Move(x, y), 0);
        s.event(Event::Down, 0);
        // Beside the bar it still holds.
        s.event(Event::Move(x - 60, y + 30), 0);
        s.event(Event::Up, 0);
        s.event(Event::Move(x - 60, y + 90), 0);
    };
    let first = s.sheet_frame().tabs[0].0;
    drag(&mut s, Scroller::List);
    let scrolled = s.sheet_frame().tabs[0].0;
    assert!(scrolled.y < first.y);
    assert_eq!((s.sheet.scroll, s.sheet.pane), (0, Pane::Overview));
    drag(&mut s, Scroller::Pane);
    assert!(s.sheet.scroll > 0);
    assert_eq!(s.sheet_frame().tabs[0].0, scrolled);
    // The keyboard brings a pane that is out of sight into the list.
    let f = s.sheet_frame();
    let (r, hit, _) = f.targets[1].clone();
    s.reach_sheet_stop(&f, r, hit, false);
    let f = s.sheet_frame();
    assert_eq!(f.tabs[0].0.y, f.shell.as_ref().unwrap().0.nav.y);
}

#[test]
#[ignore = "writes server settings previews to STELLARR_PREVIEW_DIR"]
fn preview_server_settings() {
    use std::io::Write;
    let dir = std::path::PathBuf::from(std::env::var_os("STELLARR_PREVIEW_DIR").unwrap());
    for (w, h) in [(320, 680), (680, 760), (1280, 800)] {
        for pane in [
            Pane::Overview,
            Pane::Members,
            Pane::Roles,
            Pane::Invites,
            Pane::Sounds,
        ] {
            let mut s = opened(w, h, ADMIN, "owner", pane);
            if pane == Pane::Overview {
                typed(&mut s, Hit::Field(0), "Ognisko nocne");
            }
            if pane == Pane::Roles {
                s.sheet_act(Act::Role("r-mod".into()));
            }
            let mut surface = Surface::new(w, h);
            s.draw(&mut surface);
            let path = dir.join(format!("server-{w}-{pane:?}.ppm").to_lowercase());
            let mut out = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
            write!(out, "P6\n{w} {h}\n255\n").unwrap();
            for p in surface.pixels().as_chunks::<4>().0 {
                out.write_all(&p[..3]).unwrap()
            }
            out.flush().unwrap()
        }
    }
}

/// Opens a channel, section or create scope and answers its read.
pub(super) fn scoped(perms: &[&str], open: impl FnOnce(&mut ChatScene) -> bool) -> ChatScene {
    let mut s = scene(1280, 800, perms, "me");
    assert!(open(&mut s));
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Admin(Request::Sheet)))
    ));
    s.chat_result(0, ResultView::Admin(Panel::Sheet(full(perms))));
    s
}
/// The request the next input hands the app.
pub(super) fn next(s: &mut ChatScene) -> Option<Op> {
    s.event(Event::Move(2, 2), 0);
    match s.take_action() {
        Some(Action::Chat(0, op)) => Some(op),
        _ => None,
    }
}
pub(super) fn rules() -> Vec<Rule> {
    from_json(r#"[{"roleId":"r-mod","allow":["sendMessages"],"deny":["attachFiles"]}]"#)
}

#[test]
fn channel_and_section_settings_follow_each_role() {
    use Pane::*;
    for perms in [MEMBER, MODERATOR] {
        let mut s = scoped(perms, |s| s.open_channel_settings("c1"));
        assert_eq!(s.offered(), vec![Alerts], "{perms:?}");
        assert!(s.sheet_frame().rect(&Hit::Delete).is_none());
        // A voice channel has nothing for them, and sections are for
        // people who manage channels.
        assert!(!s.open_channel_settings("c2"));
        assert!(!s.open_section_settings("g1"));
        assert!(!s.open_channel_create("text", None));
        assert!(!s.open_section_create());
        assert_eq!(s.sheet.scope, Scope::Channel("c1".into()));
    }
    let mut s = scoped(ADMIN, |s| s.open_channel_settings("c1"));
    assert_eq!(s.offered(), vec![Room, Alerts, Access]);
    assert_eq!(s.sheet.pane, Room);
    assert!(s.sheet_frame().rect(&Hit::Delete).is_some());
    assert!(s.open_channel_settings("c2"));
    assert_eq!(s.offered(), vec![Room, Access]);
    assert!(s.open_section_settings("g1"));
    assert_eq!(s.offered(), vec![Room, Access]);
    assert!(!s.open_channel_settings("../x"));
    let only = scoped(&["manageChannels"], |s| s.open_channel_settings("c1"));
    assert_eq!(only.offered(), vec![Room, Alerts, Access]);
}

#[test]
fn channel_overview_saves_its_kind_of_settings() {
    let mut s = scoped(ADMIN, |s| s.open_channel_settings("c1"));
    assert_eq!(s.sheet.form.value(0), "ogólny");
    assert_eq!(s.sheet.form.value(1), "Rozmowy");
    assert_eq!(s.sheet.form.numbers, vec![30, 0, 0]);
    typed(&mut s, Hit::Field(1), "Wieczorne rozmowy");
    choose(&mut s, 0, |o| o.value == "60");
    assert_eq!(s.sheet.form.numbers[0], 60);
    // A text channel has no person limit.
    assert!(s.sheet_frame().rect(&Hit::Act(Act::Pick(1))).is_none());
    click(&mut s, Hit::Save);
    let Some(Action::Chat(0, Op::Admin(Request::Channel(change)))) = s.take_action() else {
        panic!("no channel write")
    };
    assert_eq!(change.id.as_deref(), Some("c1"));
    assert_eq!((change.kind, change.slow_mode_seconds), ("text", 60));
    assert_eq!(change.topic, "Wieczorne rozmowy");
    s.chat_result(
        0,
        ResultView::Admin(Panel::UpdatedChannel(from_json(
            r#"{"id":"c1","name":"ogólny","topic":"Wieczorne rozmowy","kind":"text"}"#,
        ))),
    );
    assert!(s.sheet.saved && !s.sheet.dirty());
    assert_eq!(s.sheet.form.numbers[0], 60);

    let mut s = scoped(ADMIN, |s| s.open_channel_settings("c2"));
    assert!(s.sheet_frame().rect(&Hit::Field(1)).is_none());
    choose(&mut s, 1, |o| o.value == "10");
    click(&mut s, Hit::Save);
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Admin(Request::Channel(c)))) if c.kind == "voice" && c.user_limit == 10
    ));
}

#[test]
fn an_open_list_takes_the_keys_and_a_press_outside_goes_through() {
    let mut s = scoped(ADMIN, |s| s.open_channel_settings("c1"));
    let field = Hit::Act(Act::Pick(0));
    click(&mut s, field.clone());
    s.event(Event::Key(Key::Escape), 0);
    assert!(s.sheet.open && s.open_pick().is_none());
    assert_eq!(s.sheet.focus, Some(field.clone()));
    // The keyboard opens it again, and the value stays.
    s.event(Event::Key(Key::Down), 0);
    assert_eq!(s.open_pick().map(|p| p.0), Some(0));
    click(&mut s, Hit::Nav(Pane::Access));
    assert_eq!((s.sheet.pane, s.open_pick()), (Pane::Access, None));
}

#[test]
fn channel_deleted_elsewhere_closes_its_settings() {
    let mut s = scoped(ADMIN, |s| s.open_channel_settings("c1"));
    typed(&mut s, Hit::Field(0), "nowa-nazwa");
    s.sheet.queue.push_back(Wait::Load);
    let mut gone = full(ADMIN);
    gone.menu.channels.retain(|r| r.id != "c1");
    s.chat_result(0, ResultView::Admin(Panel::Sheet(gone)));
    assert!(!s.sheet.open);

    // Opened from the channels pane, it goes back there.
    let mut s = opened(1280, 800, ADMIN, "owner", Pane::Channels);
    press(&mut s, |a| matches!(a, Act::EditChannel(id) if id == "c1"));
    assert_eq!(s.sheet.scope, Scope::Channel("c1".into()));
    assert!(s.sheet.parent);
    assert!(matches!(next(&mut s), Some(Op::Admin(Request::Sheet))));
    let mut gone = full(ADMIN);
    gone.menu.channels.retain(|r| r.id != "c1");
    s.chat_result(0, ResultView::Admin(Panel::Sheet(gone)));
    assert!(s.sheet.open);
    assert_eq!(
        (&s.sheet.scope, s.sheet.pane),
        (&Scope::Server, Pane::Channels)
    );
}

#[test]
fn deleting_asks_first_and_sections_must_be_empty() {
    let mut s = scoped(ADMIN, |s| s.open_channel_settings("c1"));
    click(&mut s, Hit::Delete);
    assert!(s.take_action().is_none());
    click(&mut s, Hit::Yes);
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Moderate(Task::DeleteChannel(id)))) if id == "c1"
    ));
    s.chat_result(0, ResultView::Moderated(Moderated::ChannelDeleted));
    assert!(!s.sheet.open);

    let mut s = scoped(ADMIN, |s| s.open_section_settings("g1"));
    click(&mut s, Hit::Delete);
    assert!(s.sheet.confirm.is_none());
    assert!(!s.sheet.error.is_empty());
    let mut empty = full(ADMIN);
    empty.menu.channels.retain(|r| r.id != "c2");
    s.sheet.queue.push_back(Wait::Load);
    s.chat_result(0, ResultView::Admin(Panel::Sheet(empty)));
    click(&mut s, Hit::Delete);
    click(&mut s, Hit::Yes);
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Admin(Request::Access(Access::Delete(x))))) if x.id == "g1" && x.name == "Głosowe"
    ));
    s.chat_result(0, ResultView::Admin(Panel::Access(Rules::Deleted)));
    assert!(!s.sheet.open);
}

#[test]
fn an_answer_hands_out_the_request_it_queued() {
    // The channel's alerts are asked for as soon as the sheet's read
    // lands, with no input in between.
    let mut s = scoped(MEMBER, |s| s.open_channel_settings("c1"));
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(
            0,
            Op::Admin(Request::Notices(Source::Personal, None))
        ))
    ));
    assert!(s.take_action().is_none());
    // Its answer asks for nothing more, so an idle sheet stays quiet.
    let room = full(MEMBER).menu.channels[0].clone();
    s.chat_result(
        0,
        ResultView::Admin(Panel::Notices(
            stellarr_client::chat_ops::admin::notices::View {
                defaults: None,
                channels: vec![(room, false)],
            },
        )),
    );
    assert_eq!(s.sheet.muted, Some(false));
    assert!(s.take_action().is_none());
    // A request held behind a full slot goes out on the next turn.
    let mut s = opened(1280, 800, ADMIN, "me", Pane::Invites);
    s.sheet_act(Act::Copy("x".into()));
    s.sheet_act(Act::CreateInvite);
    assert_eq!(s.take_action(), Some(Action::Copy("x".into())));
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Moderate(Task::CreateInvite)))
    ));
    // The queue is empty now.
    assert!(s.take_action().is_none());
}

#[test]
fn muting_a_channel_saves_at_once() {
    let mut s = scoped(MEMBER, |s| s.open_channel_settings("c1"));
    assert_eq!(s.sheet.pane, Pane::Alerts);
    assert!(matches!(
        next(&mut s),
        Some(Op::Admin(Request::Notices(Source::Personal, None)))
    ));
    let room = full(MEMBER).menu.channels[0].clone();
    s.chat_result(
        0,
        ResultView::Admin(Panel::Notices(
            stellarr_client::chat_ops::admin::notices::View {
                defaults: None,
                channels: vec![(room, false)],
            },
        )),
    );
    assert_eq!(s.sheet.muted, Some(false));
    click(&mut s, Hit::Act(Act::Mute(true)));
    assert_eq!(s.sheet.muted, Some(true));
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Admin(Request::Notices(Source::Personal, Some(Notice::Mute(id, true)))))) if id == "c1"
    ));
}

#[test]
fn losing_channel_management_keeps_what_is_left() {
    let mut s = opened(1280, 800, ADMIN, "owner", Pane::Channels);
    press(&mut s, |a| matches!(a, Act::EditChannel(id) if id == "c1"));
    typed(&mut s, Hit::Field(0), "inna");
    s.composer_permissions(MEMBER.iter().map(|p| (*p).to_owned()).collect());
    s.event(Event::Move(3, 3), 0);
    assert!(s.sheet.open);
    assert_eq!(s.sheet.pane, Pane::Alerts);
    assert!(!s.sheet.dirty() && !s.sheet.error.is_empty());

    // A voice channel has nothing left; the server sheet is gone too.
    let mut s = opened(1280, 800, ADMIN, "owner", Pane::Channels);
    press(&mut s, |a| matches!(a, Act::EditChannel(id) if id == "c2"));
    s.composer_permissions(MEMBER.iter().map(|p| (*p).to_owned()).collect());
    s.event(Event::Move(3, 3), 0);
    assert!(!s.sheet.open);
}

#[test]
fn an_earlier_dialogs_answer_leaves_a_new_one_alone() {
    // A channel's settings are saved, typed back and closed before the answer.
    let mut s = scoped(ADMIN, |s| s.open_channel_settings("c1"));
    typed(&mut s, Hit::Field(1), "Wieczorne rozmowy");
    click(&mut s, Hit::Save);
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Admin(Request::Channel(_))))
    ));
    typed(&mut s, Hit::Field(1), "Rozmowy");
    s.event(Event::Key(Key::Escape), 0);
    assert!(!s.sheet.open);
    assert!(s.open_channel_create("text", None));
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Admin(Request::Sheet)))
    ));
    // The save's answer neither closes the new dialog nor reports a channel
    // it did not make; the sheet reads again what it changed.
    s.chat_result(
        0,
        ResultView::Admin(Panel::UpdatedChannel(from_json(
            r#"{"id":"c1","name":"ogólny","topic":"Wieczorne rozmowy","kind":"text"}"#,
        ))),
    );
    assert!(s.sheet.open);
    assert_eq!(s.sheet.scope, Scope::NewChannel);
    assert!(!s.live.as_ref().unwrap().notice.contains("ogólny"));
    s.chat_result(0, ResultView::Admin(Panel::Sheet(full(ADMIN))));
    assert!(matches!(next(&mut s), Some(Op::Admin(Request::Sheet))));
    s.chat_result(0, ResultView::Admin(Panel::Sheet(full(ADMIN))));
    // Its own answer still lands.
    s.event(Event::Text("gry".into()), 0);
    s.event(Event::Key(Key::Enter), 0);
    assert!(matches!(
        next(&mut s),
        Some(Op::Admin(Request::Channel(c))) if c.name == "gry"
    ));
    s.chat_result(
        0,
        ResultView::Admin(Panel::UpdatedChannel(from_json(
            r#"{"id":"c3","name":"gry","topic":"","kind":"text"}"#,
        ))),
    );
    assert!(!s.sheet.open);
    assert!(s.live.as_ref().unwrap().notice.contains("gry"));
}

#[test]
fn entry_points_open_on_what_they_name() {
    let mut s = scene(1280, 800, ADMIN, "me");
    assert!(s.open_channel_create("voice", Some("g1".into())));
    assert_eq!(
        (
            s.sheet.scope.clone(),
            s.sheet.kind,
            s.sheet.place.as_deref()
        ),
        (Scope::NewChannel, "voice", Some("g1"))
    );
    s.close_server_settings();
    assert!(s.open_section_settings("g1"));
    assert_eq!(s.sheet.scope, Scope::Section("g1".into()));
    s.close_server_settings();
    assert!(s.open_server_settings(Pane::Invites));
    assert_eq!(s.sheet.pane, Pane::Invites);
}

#[test]
fn channel_dialogs_fit_narrow_and_wide_windows() {
    for (w, h) in [(320, 640), (680, 760), (1280, 800)] {
        let opens: [&dyn Fn(&mut ChatScene) -> bool; 4] = [
            &|s| s.open_channel_settings("c1"),
            &|s| s.open_section_settings("g1"),
            &|s| s.open_channel_create("text", None),
            &|s| s.open_section_create(),
        ];
        for open in opens {
            let mut s = scene(w, h, ADMIN, "me");
            assert!(open(&mut s));
            s.chat_result(0, ResultView::Admin(Panel::Sheet(full(ADMIN))));
            for pane in s.offered() {
                s.sheet.pane = pane;
                let f = s.sheet_frame();
                assert!(f.dialog.x >= 0 && f.dialog.x + f.dialog.width as i32 <= w as i32);
                for (r, hit, scrolls) in &f.targets {
                    assert!(
                        !*scrolls
                            || (r.x >= f.main.x
                                && r.x + r.width as i32 <= f.main.x + f.main.width as i32),
                        "{w} {pane:?} {hit:?}"
                    );
                }
                let mut surface = Surface::new(w, h);
                s.draw(&mut surface);
            }
        }
    }
}

type Shot<'a> = (&'a str, &'a dyn Fn(&mut ChatScene));
#[test]
#[ignore = "writes channel dialog previews to STELLARR_PREVIEW_DIR"]
fn preview_channel_dialogs() {
    use std::io::Write;
    let dir = std::path::PathBuf::from(std::env::var_os("STELLARR_PREVIEW_DIR").unwrap());
    for (w, h) in [(320, 680), (680, 760), (1280, 800)] {
        let shots: [Shot; 6] = [
            ("room", &|s| {
                s.open_channel_settings("c1");
            }),
            ("voice", &|s| {
                s.open_channel_settings("c2");
            }),
            ("access", &|s| {
                s.open_channel_settings("c1");
            }),
            ("section", &|s| {
                s.open_section_settings("g1");
            }),
            ("new-channel", &|s| {
                s.open_channel_create("text", None);
            }),
            ("new-section", &|s| {
                s.open_section_create();
            }),
        ];
        for (name, open) in shots {
            let mut s = scene(w, h, ADMIN, "me");
            open(&mut s);
            s.chat_result(0, ResultView::Admin(Panel::Sheet(full(ADMIN))));
            if name == "access" {
                s.sheet_activate(Hit::Nav(Pane::Access));
                s.sheet.queue.push_back(Wait::List(Pane::Access));
                s.chat_result(
                    0,
                    ResultView::Admin(Panel::Access(Rules::Rules(
                        Target::Channel("c1".into()),
                        "ogólny".into(),
                        full(ADMIN).roles,
                        rules(),
                    ))),
                );
                s.sheet_act(Act::Role("r-mod".into()));
            }
            if name == "new-channel" {
                s.event(Event::Text("Nowy kanał".into()), 0);
            }
            let mut surface = Surface::new(w, h);
            s.draw(&mut surface);
            let path = dir.join(format!("channel-{w}-{name}.ppm"));
            let mut out = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
            write!(out, "P6\n{w} {h}\n255\n").unwrap();
            for p in surface.pixels().as_chunks::<4>().0 {
                out.write_all(&p[..3]).unwrap()
            }
            out.flush().unwrap()
        }
    }
}

#[test]
fn bans_share_the_member_menu_path_and_its_menu_stays_shut() {
    let mut s = opened(1280, 800, ADMIN, "owner", Pane::Members);
    from_menu(&mut s, &Act::MemberMenu("kuba".into()), web!("common.ban"));
    click(&mut s, Hit::Typed);
    s.event(Event::Text(format!("  {}", "x".repeat(300))), 0);
    click(&mut s, Hit::Yes);
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Moderate(Task::Ban(id, reason)))) if id == "kuba" && reason == "x".repeat(198)
    ));

    let mut s = scene(1280, 800, ADMIN, "me");
    s.roster_members(&[crate::roster::demo_member(
        "kuba".into(),
        "Kuba".into(),
        true,
    )]);
    assert!(s.member_menu(
        "kuba",
        crate::roster::Origin::Author,
        Rect::new(10, 10, 40, 20)
    ));
    assert!(s.open_server_settings(Pane::Members));
    assert!(s.shell.menu.is_none());
    for e in [
        Event::Move(640, 400),
        Event::Secondary,
        Event::Key(Key::Menu),
    ] {
        s.event(e, 0);
    }
    assert!(s.shell.menu.is_none() && s.sheet.open);
}

#[test]
fn the_sheet_covers_a_running_activity() {
    use crate::chat_ops::activities::Mode;
    let mut s = scene(1280, 800, ADMIN, "me");
    assert!(!s.activity_covered(Mode::Room));
    assert!(s.open_server_settings(Pane::Overview));
    assert!(s.activity_covered(Mode::Room) && s.activity_covered(Mode::Window));
}

fn heirs() -> ownership::Directory {
    ownership::Directory {
        server: ServerKey {
            id: "s".into(),
            name: "Ognisko".into(),
        },
        people: from_json(
            r#"[{"user":{"id":"me","username":"ja","displayName":"Ja"},"roleId":"r-mod","joinedAt":""},
                {"user":{"id":"kuba","username":"kuba","displayName":"Kuba"},"roleId":"r-member","joinedAt":""}]"#,
        ),
    }
}
fn ownership_sent(s: &mut ChatScene) -> bool {
    matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Admin(Request::Ownership(Some(_)))))
    )
}

#[test]
fn deleting_the_server_asks_for_its_name() {
    // Only the owner is offered the deletion.
    let s = opened(1280, 800, ADMIN, "me", Pane::Overview);
    assert!(s.sheet_frame().rect(&Hit::Delete).is_none());
    let mut s = opened(1280, 800, ADMIN, "owner", Pane::Overview);
    click(&mut s, Hit::Delete);
    assert_eq!(s.sheet.focus, Some(Hit::Typed));
    // A wrong name keeps the card and sends nothing.
    s.event(Event::Text("Ognisk".into()), 0);
    click(&mut s, Hit::Yes);
    assert!(s.sheet.confirm.is_some());
    assert!(s.take_action().is_none());
    typed(&mut s, Hit::Typed, "Ognisko");
    click(&mut s, Hit::Yes);
    assert!(s.sheet.confirm.is_none());
    assert!(ownership_sent(&mut s));
    s.chat_result(
        0,
        ResultView::Admin(Panel::Ownership(ownership::View::Changed { deleted: true })),
    );
    assert!(!s.sheet.open);
}

#[test]
fn transfer_picks_someone_who_is_still_there() {
    let s = opened(1280, 800, ADMIN, "me", Pane::Overview);
    assert!(
        !s.blocks()
            .iter()
            .any(|b| matches!(b, Block::Item { buttons, .. }
            if buttons.iter().any(|x| x.act == Act::Transfer)))
    );
    let mut s = opened(1280, 800, ADMIN, "owner", Pane::Overview);
    press(&mut s, |a| *a == Act::Transfer);
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Admin(Request::Ownership(None))))
    ));
    s.chat_result(
        0,
        ResultView::Admin(Panel::Ownership(ownership::View::Review(heirs()))),
    );
    assert_eq!(s.card_choices().len(), 2);
    // Typing narrows the people; the button waits for a pick.
    s.event(Event::Text("ku".into()), 0);
    let names = s.card_choices();
    assert_eq!(names.len(), 1);
    assert!(names[0].0.starts_with("Kuba") && names[0].0.contains("Członek"));
    click(&mut s, Hit::Yes);
    assert!(s.take_action().is_none());
    click(&mut s, Hit::Choice(0));
    assert!(s.card_choices()[0].0.starts_with('✓'));
    click(&mut s, Hit::Yes);
    assert!(ownership_sent(&mut s));
    // Someone left meanwhile: the API refuses and the sheet says so, then
    // reads again.
    s.chat_result(0, ResultView::Error("Dane zmieniły się."));
    assert!(s.sheet.open && !s.sheet.error.is_empty());
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Admin(Request::Sheet)))
    ));
    s.chat_result(0, ResultView::Admin(Panel::Sheet(full(ADMIN))));
    // A transfer that lands reads the sheet again.
    press(&mut s, |a| *a == Act::Transfer);
    s.take_action();
    s.chat_result(
        0,
        ResultView::Admin(Panel::Ownership(ownership::View::Review(heirs()))),
    );
    click(&mut s, Hit::Choice(1));
    click(&mut s, Hit::Yes);
    assert!(ownership_sent(&mut s));
    s.chat_result(
        0,
        ResultView::Admin(Panel::Ownership(ownership::View::Changed {
            deleted: false,
        })),
    );
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Admin(Request::Sheet)))
    ));
    // Nobody to hand it to: no card, a message instead.
    let mut s = opened(1280, 800, ADMIN, "owner", Pane::Overview);
    press(&mut s, |a| *a == Act::Transfer);
    s.take_action();
    let mut empty = heirs();
    empty.people.clear();
    s.chat_result(
        0,
        ResultView::Admin(Panel::Ownership(ownership::View::Review(empty))),
    );
    assert!(s.sheet.confirm.is_none() && !s.sheet.error.is_empty());
}

/// The sheet as read after Ola handed the server to Kuba elsewhere.
pub(super) fn handed_to_kuba() -> Box<Context> {
    let mut c = full(ADMIN);
    for m in &mut c.members {
        let role = match m.user.id.as_str() {
            "owner" => "r-member",
            "kuba" => "r-owner",
            _ => continue,
        };
        m.role_id = role.into();
        m.role_ids = vec![role.into()];
    }
    c
}

fn preview_of(s: &ChatScene) -> preview::Preview {
    s.blocks()
        .into_iter()
        .find_map(|b| match b {
            Block::Preview(p) => Some(*p),
            _ => None,
        })
        .expect("a preview")
}

#[test]
fn overview_previews_the_draft_where_it_lives() {
    use preview::{Line, Shade};
    let mut s = scoped(ADMIN, |s| s.open_channel_settings("c1"));
    assert_eq!(s.sheet.pane, Pane::Room);
    let p = preview_of(&s);
    assert_eq!(
        p.room,
        Some((false, "ogólny".to_owned(), "Rozmowy".to_owned()))
    );
    assert!(
        p.rail
            .contains(&Line::Row(false, "ogólny".into(), Shade::On))
    );
    // The next group with channels is drawn dimmed below.
    assert!(
        p.rail
            .contains(&Line::Caption("Głosowe".into(), Shade::Dim))
    );
    typed(&mut s, Hit::Field(0), "plany");
    typed(&mut s, Hit::Field(1), "Co dalej");
    let p = preview_of(&s);
    assert_eq!(
        p.room,
        Some((false, "plany".to_owned(), "Co dalej".to_owned()))
    );
    assert!(
        p.rail
            .contains(&Line::Row(false, "plany".into(), Shade::On))
    );
    // Cleared, the name falls back to the saved one.
    click(&mut s, Hit::Field(0));
    s.event(Event::Key(Key::SelectAll), 0);
    s.event(Event::Key(Key::Backspace), 0);
    assert_eq!(preview_of(&s).room.unwrap().1, "ogólny");

    let mut s = scoped(ADMIN, |s| s.open_section_settings("g1"));
    let p = preview_of(&s);
    assert_eq!(
        p.rail,
        [
            Line::Caption(web!("shell.textChannels").into(), Shade::Dim),
            Line::Row(false, "ogólny".into(), Shade::Dim),
            Line::Caption("Głosowe".into(), Shade::On),
            Line::Row(true, "Przy ognisku".into(), Shade::Plain),
        ]
    );
    assert!(p.side.unwrap().0.starts_with('1'));
    typed(&mut s, Hit::Field(0), "Rozmowy");
    assert!(
        preview_of(&s)
            .rail
            .contains(&Line::Caption("Rozmowy".into(), Shade::On))
    );
    for w in [320, 680, 1280] {
        s.resize(w, 800);
        let mut surface = Surface::new(w, 800);
        s.draw(&mut surface);
    }
}

/// Two loose text channels, a section with a voice channel listed before its
/// text one, and an empty section.
fn sortable(s: &mut ChatScene) {
    let c = s.sheet.context.as_mut().unwrap();
    c.menu.channels = from_json(
        r#"[{"id":"c1","name":"ogólny","topic":"","kind":"text"},
            {"id":"c3","name":"memy","topic":"","kind":"text"},
            {"sectionId":"g1","id":"c2","name":"Przy ognisku","topic":"","kind":"voice"},
            {"sectionId":"g1","id":"c5","name":"czat","topic":"","kind":"text"}]"#,
    );
    c.menu.sections = from_json(r#"[{"id":"g1","name":"Głosowe"},{"id":"g2","name":"Gry"}]"#);
}
fn room(id: &str) -> Sort {
    Sort::Room(id.into())
}
fn section(id: &str) -> Sort {
    Sort::Section(id.into())
}
/// Carries a handle with the pointer to the top or bottom of a row.
pub(super) fn carry(s: &mut ChatScene, from: Sort, to: Sort, after: bool) {
    let f = s.sheet_frame();
    let (g, _) = f.rect(&Hit::Grip(from)).expect("handle on screen");
    let (r, _) = f.sorts.iter().find(|(_, k)| *k == to).cloned().unwrap();
    s.event(Event::Move(g.x + 6, g.y + 6), 0);
    s.event(Event::Down, 0);
    let y = if after {
        r.y + r.height as i32 - 4
    } else {
        r.y + 4
    };
    s.event(Event::Move(r.x + 80, y), 0);
    s.event(Event::Up, 0);
}
fn moved(s: &mut ChatScene) -> Option<order::Change> {
    match s.take_action() {
        Some(Action::Chat(0, Op::Admin(Request::Order(Some(change))))) => Some(change),
        None => None,
        other => panic!("unexpected {other:?}"),
    }
}
fn index(s: &ChatScene, id: &str) -> usize {
    let c = s.sheet.context.as_ref().unwrap();
    c.menu.channels.iter().position(|r| r.id == id).unwrap()
}
/// Answers a move with the order the sheet already shows.
fn settle(s: &mut ChatScene) {
    let c = s.sheet.context.as_ref().unwrap();
    let layout = order::Layout {
        rooms: c.menu.channels.clone(),
        sections: c.menu.sections.clone(),
    };
    s.chat_result(0, ResultView::Admin(Panel::Order(Arc::new(layout))));
    assert!(s.sheet.queue.is_empty());
}

#[test]
fn channels_move_by_their_handles() {
    let mut s = opened(1280, 1000, ADMIN, "owner", Pane::Channels);
    sortable(&mut s);
    // Each group lists its text channels before its voice ones, as the rail.
    let rows: Vec<_> = s.sheet_frame().sorts.into_iter().map(|(_, k)| k).collect();
    assert_eq!(
        rows,
        [
            Sort::Loose,
            room("c1"),
            room("c3"),
            section("g1"),
            room("c5"),
            room("c2"),
            section("g2"),
            section("g2"),
        ]
    );
    let seen = |s: &ChatScene| {
        let c = s.sheet.context.as_ref().unwrap();
        Arc::new(order::Layout {
            rooms: c.menu.channels.clone(),
            sections: c.menu.sections.clone(),
        })
    };
    carry(&mut s, room("c3"), room("c1"), false);
    assert_eq!(
        moved(&mut s),
        Some(order::Change {
            seen: seen(&s),
            index: 1,
            target: Move::Beside {
                other: 0,
                after: false
            },
        })
    );
    // The server's order replaces the shown one.
    let c = s.sheet.context.as_ref().unwrap();
    let mut rooms = c.menu.channels.clone();
    rooms.swap(0, 1);
    let sections = c.menu.sections.clone();
    s.chat_result(
        0,
        ResultView::Admin(Panel::Order(Arc::new(order::Layout { rooms, sections }))),
    );
    let rows: Vec<_> = s.sheet_frame().sorts.into_iter().map(|(_, k)| k).collect();
    assert_eq!(rows[1..3], [room("c3"), room("c1")]);

    // Into a section by its row, even an empty one; out of one by the
    // caption over the loose channels.
    carry(&mut s, room("c1"), section("g2"), false);
    let change = moved(&mut s).unwrap();
    assert_eq!(
        (change.index, change.target),
        (index(&s, "c1"), Move::Section(Some("g2".into())))
    );
    settle(&mut s);
    carry(&mut s, room("c5"), Sort::Loose, false);
    let change = moved(&mut s).unwrap();
    assert_eq!(
        (change.index, change.target),
        (index(&s, "c5"), Move::Section(None))
    );
    settle(&mut s);
    // A section moves with its channels, by the top or bottom of them.
    carry(&mut s, section("g2"), room("c5"), false);
    let change = moved(&mut s).unwrap();
    assert_eq!(
        (change.index, change.target),
        (
            1,
            Move::SectionBeside {
                other: 0,
                after: false
            }
        )
    );
    settle(&mut s);

    // Nothing goes out for a voice channel among text ones, a drop where
    // the row already is, a click on a handle, or a drag called off.
    carry(&mut s, room("c2"), room("c5"), false);
    assert_eq!(moved(&mut s), None);
    carry(&mut s, room("c3"), room("c1"), false);
    assert_eq!(moved(&mut s), None);
    let (g, _) = s.sheet_frame().rect(&Hit::Grip(room("c1"))).unwrap();
    s.event(Event::Move(g.x + 6, g.y + 6), 0);
    s.event(Event::Down, 0);
    s.event(Event::Up, 0);
    assert_eq!(moved(&mut s), None);
    s.event(Event::Down, 0);
    s.event(Event::Move(g.x + 6, g.y + 200), 0);
    assert!(s.sheet.drag.is_some());
    s.event(Event::Key(Key::Escape), 0);
    assert!(s.sheet.open && s.sheet.drag.is_none());
    s.event(Event::Up, 0);
    assert_eq!(moved(&mut s), None);
    // A finger that held still on a handle carries it before it moves.
    s.event(Event::Move(g.x + 6, g.y + 6), 0);
    s.event(Event::Lift, 0);
    assert!(s.carries());
    s.event(Event::Leave, 0);
    s.event(Event::Up, 0);
    assert!(!s.carries() && moved(&mut s).is_none());
    for w in [360, 1280] {
        s.resize(w, 800);
        let mut surface = Surface::new(w, 800);
        s.draw(&mut surface);
    }
}

#[test]
fn keyboard_carries_channels_and_sections() {
    let mut s = opened(1280, 1000, ADMIN, "owner", Pane::Channels);
    sortable(&mut s);
    s.sheet.focus = Some(Hit::Grip(room("c1")));
    s.event(Event::Text(" ".into()), 0);
    assert!(s.sheet.drag.is_some());
    // Past #memy, then into the next section before #czat.
    s.event(Event::Key(Key::Down), 0);
    s.event(Event::Key(Key::Down), 0);
    s.event(Event::Key(Key::Enter), 0);
    let change = moved(&mut s).unwrap();
    assert_eq!(
        (change.index, change.target),
        (
            0,
            Move::Beside {
                other: index(&s, "c5"),
                after: false
            }
        )
    );
    settle(&mut s);
    // Down to the empty section, then the drop is called off.
    s.event(Event::Text(" ".into()), 0);
    for _ in 0..4 {
        s.event(Event::Key(Key::Down), 0);
    }
    s.event(Event::Key(Key::Escape), 0);
    assert!(s.sheet.open && s.sheet.drag.is_none());
    assert_eq!(moved(&mut s), None);
    s.event(Event::Text(" ".into()), 0);
    for _ in 0..4 {
        s.event(Event::Key(Key::Down), 0);
    }
    s.event(Event::Text(" ".into()), 0);
    assert_eq!(
        moved(&mut s).unwrap().target,
        Move::Section(Some("g2".into()))
    );
    settle(&mut s);
    // Sections step past each other.
    s.sheet.focus = Some(Hit::Grip(section("g2")));
    s.event(Event::Key(Key::Enter), 0);
    s.event(Event::Key(Key::Up), 0);
    s.event(Event::Key(Key::Enter), 0);
    let change = moved(&mut s).unwrap();
    assert_eq!(
        (change.index, change.target),
        (
            1,
            Move::SectionBeside {
                other: 0,
                after: false
            }
        )
    );
}

#[test]
fn moves_wait_their_turn_and_a_failed_one_reads_the_order_again() {
    let mut s = opened(1280, 1000, ADMIN, "owner", Pane::Channels);
    sortable(&mut s);
    carry(&mut s, room("c3"), room("c1"), false);
    assert!(moved(&mut s).is_some());
    // Another lift waits for the answer.
    carry(&mut s, room("c5"), Sort::Loose, false);
    assert_eq!(moved(&mut s), None);
    assert!(!s.sheet.error.is_empty());
    s.chat_result(
        0,
        ResultView::Error("Lista kanałów zmieniła się. Sprawdź ponownie kolejność."),
    );
    assert_eq!(s.sheet.error, web!("srv.channels.moveFailed"));
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Admin(Request::Sheet)))
    ));
}

#[test]
fn a_carried_channel_deleted_elsewhere_or_lost_access_sends_nothing() {
    let mut s = opened(1280, 1000, ADMIN, "owner", Pane::Channels);
    sortable(&mut s);
    let f = s.sheet_frame();
    let (g, _) = f.rect(&Hit::Grip(room("c3"))).unwrap();
    let (r, _) = f
        .sorts
        .iter()
        .find(|(_, k)| *k == room("c1"))
        .cloned()
        .unwrap();
    s.event(Event::Move(g.x + 6, g.y + 6), 0);
    s.event(Event::Down, 0);
    s.event(Event::Move(r.x + 80, r.y + 4), 0);
    // Someone deletes #memy while it is carried.
    s.sheet
        .context
        .as_mut()
        .unwrap()
        .menu
        .channels
        .retain(|r| r.id != "c3");
    s.event(Event::Up, 0);
    assert_eq!(moved(&mut s), None);

    sortable(&mut s);
    let (g, _) = s.sheet_frame().rect(&Hit::Grip(room("c3"))).unwrap();
    s.event(Event::Move(g.x + 6, g.y + 6), 0);
    s.event(Event::Down, 0);
    s.event(Event::Move(r.x + 80, r.y + 4), 0);
    // Channel management is taken away mid-drag.
    s.composer_permissions(MEMBER.iter().map(|p| (*p).to_owned()).collect());
    s.event(Event::Up, 0);
    assert!(!s.sheet.open);
    assert!(s.take_action().is_none());
}

#[test]
fn edge_speed_follows_the_web_band() {
    assert_eq!(sorting::edge_speed(250, 0, 500), 0);
    let (near, nearer) = (
        sorting::edge_speed(480, 0, 500),
        sorting::edge_speed(495, 0, 500),
    );
    assert!(0 < near && near < nearer && nearer <= 14);
    assert_eq!(
        sorting::edge_speed(600, 0, 500),
        sorting::edge_speed(500, 0, 500)
    );
    assert_eq!(
        sorting::edge_speed(-20, 0, 500),
        -sorting::edge_speed(520, 0, 500)
    );
    assert_eq!(sorting::edge_speed(0, 0, 0), 0);
}

#[test]
fn a_carried_row_scrolls_the_column_at_its_edges() {
    let mut s = opened(1280, 420, ADMIN, "owner", Pane::Channels);
    sortable(&mut s);
    let f = s.sheet_frame();
    assert!(f.max > 0, "the pane overflows the window");
    let bottom = f.body.y + f.body.height as i32;
    let (g, _) = f.rect(&Hit::Grip(room("c1"))).expect("handle on screen");
    s.event(Event::Move(g.x + 6, g.y + 6), 0);
    s.event(Event::Down, 0);
    // Held at the bottom edge, the column follows frame by frame up to its end.
    s.event(Event::Move(g.x + 80, bottom - 2), 0);
    assert!(s.sheet_tick(1000), "the first frame only starts");
    assert_eq!(s.sheet.scroll, 0);
    assert!(s.sheet_tick(1016));
    let first = s.sheet.scroll;
    assert!(first > 0 && first <= 14);
    let mut now = 1016;
    while s.sheet_tick(now + 16) {
        now += 16;
    }
    assert_eq!(s.sheet.scroll, f.max);
    // Away from the edges it stays; at the top it goes back.
    s.event(
        Event::Move(g.x + 80, f.body.y + f.body.height as i32 / 2),
        0,
    );
    assert!(!s.sheet_tick(now + 32));
    assert_eq!(s.sheet.scroll, f.max);
    s.event(Event::Move(g.x + 80, f.body.y + 1), 0);
    s.sheet_tick(now + 48);
    s.sheet_tick(now + 64);
    assert!(s.sheet.scroll < f.max);
    s.event(Event::Key(Key::Escape), 0);
    assert!(s.sheet.drag.is_none() && !s.sheet_tick(now + 80));
    // A handle carried by the keyboard never scrolls on its own.
    s.sheet.scroll = 0;
    s.sheet.focus = Some(Hit::Grip(room("c1")));
    s.event(Event::Text(" ".into()), 0);
    assert!(s.sheet.drag.is_some());
    s.pointer = Some((g.x + 80, bottom - 2));
    assert!(!s.sheet_tick(now + 96));
    assert_eq!(s.sheet.scroll, 0);
}

#[test]
fn a_settings_title_keeps_to_one_line() {
    // The short dialogs wrap theirs; settings cut it, as the web's bar does.
    let mut s = scene(320, 680, &["manageServer"], "me");
    let i = s.shell.server;
    s.shell.servers[i] = "Klub miłośników planszówek i długich wieczorów".into();
    assert!(s.open_server_settings(Pane::Room));
    let f = s.sheet_frame();
    assert!(f.head.is_empty());
    s.shell.servers[i] = "Klub".into();
    assert_eq!(f.bar, s.sheet_frame().bar);
}

#[test]
fn a_reader_has_the_sheet_alone_and_acts_only_inside_it() {
    use crate::accessibility::{Snapshot, Target as Access};
    use accesskit::{Action as Ask, Role};
    let tree = |s: &ChatScene| Snapshot::new(1., None, Some(s));
    let opens: [fn(&mut ChatScene); 8] = [
        |s| assert!(s.open_server_settings(Pane::Overview)),
        |s| assert!(s.open_channel_settings("c1")),
        |s| assert!(s.open_section_settings("g1")),
        |s| assert!(s.open_channel_create("text", None)),
        |s| assert!(s.open_section_create()),
        |s| assert!(s.open_invite()),
        |s| s.open_discover(),
        |s| s.open_new_server(),
    ];
    for open in opens {
        let mut s = scene(1280, 800, ADMIN, "me");
        // What a reader held before the sheet opened.
        let before = tree(&s);
        let field = before
            .items
            .iter()
            .find(|i| *i.target() == Access::Shell(crate::shell::Control::Input))
            .unwrap();
        open(&mut s);
        if let Some(Action::Chat(0, Op::Admin(Request::Sheet))) = s.take_action() {
            s.chat_result(0, ResultView::Admin(Panel::Sheet(full(ADMIN))));
        }
        let scope = s.sheet.scope.clone();
        assert!(s.sheet.open, "{scope:?}");
        let t = tree(&s);
        assert_eq!(t.items[0].node.role(), Role::Dialog, "{scope:?}");
        assert!(
            t.items.iter().all(|i| !matches!(
                i.target(),
                Access::Shell(_)
                    | Access::Message(_)
                    | Access::Panel(_)
                    | Access::Social(_)
                    | Access::Activity(_)
            )),
            "{scope:?}"
        );
        let stops: Vec<_> = t
            .items
            .iter()
            .filter(|i| matches!(i.target(), Access::SheetStop(_)))
            .collect();
        assert!(!stops.is_empty(), "{scope:?}");
        for stop in &stops {
            let role = stop.node.role();
            assert!(
                stop.node.label().is_some_and(|l| !l.trim().is_empty()),
                "{scope:?} {role:?} has no name"
            );
            // Enter in a field saves, joins or creates: no click there.
            if matches!(
                role,
                Role::TextInput | Role::MultilineTextInput | Role::SearchInput
            ) {
                assert!(!stop.node.supports_action(Ask::Click), "{scope:?}");
            }
        }
        // The keyboard's place in the sheet is the reader's.
        s.event(Event::Tab { reverse: false }, 0);
        let focused: Vec<_> = tree(&s).items.into_iter().filter(|i| i.focused).collect();
        assert_eq!(focused.len(), 1, "{scope:?}");
        // A control behind the sheet takes no focus, so no click follows.
        assert!(!field.focus(None, Some(&mut s)), "{scope:?}");
        assert_eq!(s.focus.focused, Some(crate::shell::Control::Input));
        // The sheet's own close, reached and pressed by the reader.
        let close = stops
            .iter()
            .find(|i| i.node.label() == Some(web!("common.close")))
            .unwrap_or_else(|| panic!("{scope:?} has no close"));
        assert!(close.focus(None, Some(&mut s)));
        assert_eq!(s.sheet.focus, Some(Hit::Close));
        s.event(Event::Key(Key::Enter), 0);
        assert!(!s.sheet.open, "{scope:?}");
        assert!(
            tree(&s)
                .items
                .iter()
                .any(|i| *i.target() == Access::Shell(crate::shell::Control::Input)),
            "{scope:?}"
        );
    }
}

#[test]
fn a_reader_in_a_delete_question_cannot_confirm_it_from_behind() {
    use crate::accessibility::{Snapshot, Target as Access};
    use accesskit::Role;
    let tree = |s: &ChatScene| Snapshot::new(1., None, Some(s));
    let mut s = scene(1280, 800, ADMIN, "me");
    let before = tree(&s);
    assert!(s.open_channel_settings("c1"));
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Admin(Request::Sheet)))
    ));
    s.chat_result(0, ResultView::Admin(Panel::Sheet(full(ADMIN))));
    click(&mut s, Hit::Delete);
    // The question is read, with its two answers and nothing under it.
    let t = tree(&s);
    assert!(t.items.iter().any(|i| i.node.role() == Role::AlertDialog));
    let answers: Vec<_> = t
        .items
        .iter()
        .filter(|i| matches!(i.target(), Access::SheetStop(_)))
        .map(|i| i.node.label().unwrap_or_default().to_owned())
        .collect();
    assert_eq!(answers.len(), 2, "{answers:?}");
    while s.sheet.focus != Some(Hit::Yes) {
        s.event(Event::Tab { reverse: false }, 0);
    }
    // Everything a reader held before the sheet opened is refused, so the
    // click that would follow never becomes the sheet's Enter.
    for item in &before.items {
        assert!(!item.focus(None, Some(&mut s)));
    }
    assert!(s.take_action().is_none());
    assert_eq!(s.sheet.focus, Some(Hit::Yes));
    assert!(s.sheet.confirm.is_some());
}
