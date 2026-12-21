use super::*;
use stellarr_client::chat_ops::admin::Server;
use stellarr_client::from_json;

const MEMBER: &[&str] = &["viewChannel", "sendMessages", "createInvite"];
const MODERATOR: &[&str] = &[
    "viewChannel",
    "moderateMembers",
    "manageBans",
    "viewAuditLog",
];
const ADMIN: &[&str] = &["administrator"];

fn context(perms: &[&str], roles: &[&str]) -> Box<Context> {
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
            r#"[{"id":"i1","url":"https://stellarr.test/i/abc","uses":2,"createdByName":"Ola","expiresAt":null}]"#,
        )),
        bans: Some(from_json(
            r#"[{"userId":"zed","displayName":"Zed","reason":"spam"}]"#,
        )),
        audit: Some(from_json(
            r#"[{"at":"2026-12-01T10:00:00Z","summary":"Zmieniono nazwę serwera","actor":{"displayName":"Ola"}}]"#,
        )),
        emoji: Some(from_json(r#"[{"id":"e1","shortcode":"party_frog"}]"#)),
        board: Some(from_json(
            r#"{"sounds":[{"id":"b1","name":"Brawa","glyph":"👏","url":"/assets/a","durationSeconds":2.0,"trimStartSeconds":0.0,"trimEndSeconds":1.5}],
                "settings":{"everyoneCanPlay":true,"rateLimited":false},"canManage":true,"canPlay":true}"#,
        )),
    })
}
fn full(perms: &[&str]) -> Box<Context> {
    context(perms, &["r-owner", "r-mod", "r-member"])
}
fn scene(w: u32, h: u32, perms: &[&str], me: &str) -> ChatScene {
    let mut s = ChatScene::connected(w, h, "Ognisko".into(), "Ja".into(), vec!["ogólny".into()]);
    s.me_id(me.into());
    s.composer_permissions(perms.iter().map(|p| (*p).to_owned()).collect());
    s
}
fn opened(w: u32, h: u32, perms: &[&str], me: &str, pane: Pane) -> ChatScene {
    let mut s = scene(w, h, perms, me);
    assert!(s.open_server_settings(pane));
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Admin(Request::Sheet)))
    ));
    s.chat_result(0, ResultView::Admin(Panel::Sheet(full(perms))));
    assert!(s.take_action().is_none());
    s
}
/// Scrolls a target into view the way a person would, then clicks it.
fn click(s: &mut ChatScene, hit: Hit) {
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
fn press(s: &mut ChatScene, f: impl Fn(&Act) -> bool) {
    let hit = act(s, f);
    click(s, hit)
}
fn act(s: &ChatScene, f: impl Fn(&Act) -> bool) -> Hit {
    s.sheet_frame()
        .targets
        .iter()
        .find_map(|(_, h, _)| matches!(h, Hit::Act(a) if f(a)).then(|| h.clone()))
        .expect("action on screen")
}
fn typed(s: &mut ChatScene, field: Hit, text: &str) {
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
    // The account and server list stays where it was.
    s.open_admin();
    assert!(!s.sheet.open);
    assert!(s.tools.is_open());
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Admin(Request::Menu)))
    ));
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
    // An empty name never leaves the dialog.
    typed(&mut s, Hit::Field(0), " ");
    click(&mut s, Hit::Save);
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
    let edit = act(&s, |a| matches!(a, Act::Role(Some(id)) if id == "r-mod"));
    click(&mut s, edit);
    assert_eq!(s.sheet.role, Some(Some("r-mod".into())));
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
    let edit = act(&s, |a| matches!(a, Act::Role(Some(id)) if id == "r-mod"));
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
fn role_editor_toggles_permissions_and_colour() {
    let mut s = opened(1280, 800, &["manageRoles"], "me", Pane::Roles);
    let new = act(&s, |a| matches!(a, Act::Role(None)));
    click(&mut s, new);
    typed(&mut s, Hit::Field(0), "Pomocnik");
    let swatch = act(&s, |a| matches!(a, Act::Color("#1db954")));
    click(&mut s, swatch);
    let bans = act(&s, |a| matches!(a, Act::Permission("manageBans")));
    click(&mut s, bans);
    click(&mut s, Hit::Save);
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Admin(Request::Role(None, name, color, perms))))
            if name == "Pomocnik" && color == "#1db954" && perms.contains(&"manageBans".to_owned())
    ));
    // The owner role is shown but never edited.
    let mut s = opened(1280, 800, &["manageRoles"], "me", Pane::Roles);
    s.sheet_act(Act::Role(Some("r-owner".into())));
    assert!(!s.sheet_frame().targets.iter().any(|(_, h, _)| matches!(
        h,
        Hit::Field(_) | Hit::Act(Act::Permission(_) | Act::Color(_))
    )));
}

#[test]
fn members_pane_offers_what_each_permission_allows() {
    let s = opened(1280, 800, MODERATOR, "me", Pane::Members);
    let targets: Vec<_> = s.sheet_frame().targets.into_iter().map(|t| t.1).collect();
    assert!(targets.contains(&Hit::Act(Act::Kick("kuba".into(), "Kuba".into()))));
    assert!(targets.contains(&Hit::Act(Act::Ban("kuba".into(), "Kuba".into()))));
    assert!(
        !targets
            .iter()
            .any(|h| matches!(h, Hit::Act(Act::Assign(..))))
    );
    // Nobody acts on the owner or on themselves.
    assert!(
        !targets
            .iter()
            .any(|h| matches!(h, Hit::Act(Act::Kick(id, _)) if id == "owner" || id == "me"))
    );
    let s = opened(1280, 800, &["manageMembers"], "me", Pane::Members);
    let targets: Vec<_> = s.sheet_frame().targets.into_iter().map(|t| t.1).collect();
    assert!(targets.contains(&Hit::Act(Act::Assign("kuba".into(), "r-member".into()))));
    assert!(
        !targets
            .iter()
            .any(|h| matches!(h, Hit::Act(Act::Kick(..) | Act::Ban(..))))
    );
}

#[test]
fn removals_wait_for_confirmation() {
    let mut s = opened(1280, 800, MODERATOR, "me", Pane::Members);
    click(&mut s, Hit::Act(Act::Kick("kuba".into(), "Kuba".into())));
    assert!(s.sheet.confirm.is_some());
    assert!(s.take_action().is_none());
    click(&mut s, Hit::No);
    assert!(s.sheet.confirm.is_none());
    click(&mut s, Hit::Act(Act::Ban("kuba".into(), "Kuba".into())));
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
fn role_question_assigns_the_chosen_role() {
    let mut s = opened(1280, 800, &["manageMembers"], "me", Pane::Members);
    click(
        &mut s,
        Hit::Act(Act::Assign("kuba".into(), "r-member".into())),
    );
    let names: Vec<_> = s.sheet.choices.iter().map(|c| c.0.as_str()).collect();
    assert_eq!(names, ["Moderator"]);
    click(&mut s, Hit::Choice(0));
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Moderate(Task::Assign(user, role)))) if user == "kuba" && role == "r-mod"
    ));
}

#[test]
fn invites_and_emoji_writes() {
    let mut s = opened(1280, 800, ADMIN, "me", Pane::Invites);
    press(&mut s, |a| matches!(a, Act::CreateInvite));
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Moderate(Task::CreateInvite)))
    ));
    press(&mut s, |a| matches!(a, Act::Copy(_)));
    assert_eq!(
        s.take_action(),
        Some(Action::Copy("https://stellarr.test/i/abc".into()))
    );
    press(&mut s, |a| matches!(a, Act::Revoke(_)));
    click(&mut s, Hit::Yes);
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Moderate(Task::Revoke(id)))) if id == "i1"
    ));
    assert!(s.sheet.invites.as_ref().unwrap().is_empty());

    click(&mut s, Hit::Nav(Pane::Emoji));
    typed(&mut s, Hit::Field(0), "Bad Code!");
    press(&mut s, |a| matches!(a, Act::UploadEmoji));
    assert!(s.take_action().is_none());
    assert!(!s.sheet.error.is_empty());
    typed(&mut s, Hit::Field(0), "new_frog");
    press(&mut s, |a| matches!(a, Act::UploadEmoji));
    assert_eq!(s.take_action(), Some(Action::BrowseImage));
    s.image_selected("frog.png".into());
    assert!(s.take_action().is_none(), "upload waits for confirmation");
    click(&mut s, Hit::Yes);
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Admin(Request::Assets(Assets::Upload(Image::Emoji(code), _))))) if code == "new_frog"
    ));
}

#[test]
fn list_dialog_over_the_sheet_returns_to_it() {
    let mut s = opened(1280, 800, ADMIN, "owner", Pane::Webhooks);
    press(&mut s, |a| matches!(a, Act::Webhooks));
    assert!(s.tools.is_open() && s.tools.busy);
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Admin(Request::Webhooks(_))))
    ));
    // "Back to settings" in the list dialog lands on the sheet again.
    let menu = full(ADMIN).menu;
    s.chat_result(0, ResultView::Admin(Panel::Menu(menu)));
    assert!(!s.tools.is_open());
    assert!(s.sheet.open);
    s.event(Event::Move(2, 2), 0);
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Admin(Request::Sheet)))
    ));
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
                s.sheet_act(Act::Role(Some("r-mod".into())));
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
