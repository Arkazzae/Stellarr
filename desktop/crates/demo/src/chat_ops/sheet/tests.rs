use super::*;
use panes::{Block, Control};
use sorting::Sort;
use stellarr_client::chat_ops::admin::order::{self, Target as Move};
use stellarr_client::chat_ops::admin::{Server, bots};
use stellarr_client::from_json;

const MEMBER: &[&str] = &["viewChannel", "sendMessages", "createInvite"];
const MODERATOR: &[&str] = &[
    "viewChannel",
    "moderateMembers",
    "manageBans",
    "viewAuditLog",
];
pub(super) const ADMIN: &[&str] = &["administrator"];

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
fn bot_sent(s: &mut ChatScene) -> Option<bots::Action> {
    match s.take_action() {
        Some(Action::Chat(0, Op::Admin(Request::Bots(a)))) => Some(a),
        _ => None,
    }
}
/// Two bots: one to install, and one installed on #ogólny whose newer
/// revision and new operator wait to be accepted.
fn catalogue(kostka: bool, pogoda: bool) -> ResultView {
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
const HOOK_URL: &str = "https://stellarr.test/api/webhooks/h2/sekretny-token";
fn hook(id: &str, name: &str) -> Hook {
    from_json(&format!(
        r#"{{"id":"{id}","name":"{name}","channelId":"c1","createdAt":"2026-12-01T10:00:00Z","rotatedAt":null}}"#
    ))
}
fn hooks_listed(n: usize) -> ResultView {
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
            Block::Section(t) | Block::Note(t) | Block::Alert(t) => out += &t,
            Block::Row(t, d, c) => {
                out += &t;
                out += &d;
                if let Control::Value(v) | Control::Choice(_, v) = c {
                    out += &v
                }
            }
            Block::Item { title, detail, .. } => {
                out += &title;
                out += &detail
            }
            _ => {}
        }
        out.push('\n');
    }
    out
}
fn hook_sent(s: &mut ChatScene) -> Option<webhooks::Action> {
    match s.take_action() {
        Some(Action::Chat(0, Op::Admin(Request::Webhooks(a)))) => Some(a),
        _ => None,
    }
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
/// Opens the list of a picked value and takes an option with the keyboard.
pub(super) fn choose(s: &mut ChatScene, slot: usize, f: impl Fn(&picks::Picked) -> bool) {
    click(s, Hit::Act(Act::Pick(slot)));
    assert_eq!(s.picking().map(|p| p.0), Some(slot));
    let at = s.pick_options(slot).iter().position(f).expect("an option");
    s.event(Event::Key(Key::Home), 0);
    for _ in 0..at {
        s.event(Event::Key(Key::Down), 0);
    }
    s.event(Event::Key(Key::Enter), 0);
    assert!(s.picking().is_none());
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

/// Opens a channel, section or create scope and answers its read.
fn scoped(perms: &[&str], open: impl FnOnce(&mut ChatScene) -> bool) -> ChatScene {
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
fn next(s: &mut ChatScene) -> Option<Op> {
    s.event(Event::Move(2, 2), 0);
    match s.take_action() {
        Some(Action::Chat(0, op)) => Some(op),
        _ => None,
    }
}
fn rules() -> Vec<Rule> {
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
    assert!(s.sheet.open && s.picking().is_none());
    assert_eq!(s.sheet.focus, Some(field.clone()));
    // The keyboard opens it again, and the value stays.
    s.event(Event::Key(Key::Down), 0);
    assert_eq!(s.picking().map(|p| p.0), Some(0));
    click(&mut s, Hit::Nav(Pane::Access));
    assert_eq!((s.sheet.pane, s.picking()), (Pane::Access, None));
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
    press(
        &mut s,
        |a| matches!(a, Act::Role(Some(id)) if id == "r-mod"),
    );
    assert_eq!(s.sheet.form.perms, vec!["sendMessages".to_owned()]);
    assert_eq!(s.sheet.form.deny, vec!["attachFiles".to_owned()]);
    click(&mut s, Hit::Act(Act::Grant("attachFiles", 0)));
    click(&mut s, Hit::Act(Act::Grant("viewChannel", 2)));
    assert!(s.sheet.dirty());
    click(&mut s, Hit::Save);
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
fn create_channel_dialog_names_it_where_it_sits() {
    let mut s = scoped(ADMIN, |s| s.open_channel_create("text", None));
    assert_eq!(s.sheet.scope, Scope::NewChannel);
    assert_eq!(s.sheet.focus, Some(Hit::Field(0)));
    let fresh = |s: &ChatScene| {
        let b = s.blocks();
        let at = b.iter().position(|x| matches!(x, Block::Fresh(_))).unwrap();
        let caption = b[..at]
            .iter()
            .rev()
            .find_map(|x| match x {
                Block::Caption(c, None) => Some(c.clone()),
                _ => None,
            })
            .unwrap();
        (caption, matches!(b[at], Block::Fresh(true)))
    };
    assert_eq!(fresh(&s), (web!("shell.textChannels").into(), false));
    s.event(Event::Text("Nowy Kanał  2!".into()), 0);
    assert_eq!(scope::slug(s.sheet.form.value(0)), "nowy-kanał-2");
    click(&mut s, Hit::Act(Act::Kind));
    assert_eq!(fresh(&s), (web!("shell.voiceChannels").into(), true));
    press(
        &mut s,
        |a| matches!(a, Act::Move(Some(id), _) if id == "g1"),
    );
    assert_eq!(fresh(&s), ("Głosowe".into(), true));
    assert_eq!(s.sheet.focus, Some(Hit::Field(0)));
    s.event(Event::Key(Key::Enter), 0);
    let Some(Action::Chat(0, Op::Admin(Request::Channel(c)))) = s.take_action() else {
        panic!("no create")
    };
    assert_eq!(c.id, None);
    assert_eq!((c.name.as_str(), c.kind), ("nowy-kanał-2", "voice"));
    assert_eq!(c.section.as_deref(), Some("g1"));
    s.chat_result(
        0,
        ResultView::Admin(Panel::UpdatedChannel(from_json(
            r#"{"id":"c3","name":"nowy-kanał-2","topic":"","kind":"voice","sectionId":"g1"}"#,
        ))),
    );
    assert!(!s.sheet.open);
    // An empty name sends nothing and Cancel closes.
    let mut s = scoped(ADMIN, |s| s.open_channel_create("voice", Some("g1".into())));
    click(&mut s, Hit::Save);
    assert!(s.take_action().is_none());
    click(&mut s, Hit::Reset);
    assert!(!s.sheet.open);
}

#[test]
fn create_section_dialog_adds_it_under_the_others() {
    let mut s = scoped(ADMIN, |s| s.open_section_create());
    assert!(matches!(s.blocks().last(), Some(Block::Note(_))));
    s.event(Event::Text("Gry".into()), 0);
    s.event(Event::Key(Key::Enter), 0);
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Admin(Request::Access(Access::Section(None, name))))) if name == "Gry"
    ));
    s.chat_result(
        0,
        ResultView::Admin(Panel::Access(Rules::Section(
            stellarr_client::chat_ops::admin::access::Section {
                id: "g2".into(),
                name: "Gry".into(),
            },
        ))),
    );
    assert!(!s.sheet.open);
}

#[test]
fn a_create_dialog_waits_for_what_it_makes() {
    let mut s = scoped(ADMIN, |s| s.open_channel_create("text", None));
    s.event(Event::Text("gry".into()), 0);
    s.event(Event::Key(Key::Enter), 0);
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Admin(Request::Channel(_))))
    ));
    // Nothing dismisses it or changes what was sent until the answer.
    s.event(Event::Key(Key::Escape), 0);
    click(&mut s, Hit::Reset);
    click(&mut s, Hit::Close);
    s.sheet.focus = Some(Hit::Field(0));
    s.event(Event::Text("x".into()), 0);
    s.event(Event::Key(Key::Backspace), 0);
    click(&mut s, Hit::Act(Act::Kind));
    assert!(s.sheet.open);
    assert_eq!((s.sheet.form.value(0), s.sheet.kind), ("gry", "text"));
    // A refusal shows in the dialog, which closes again after it.
    s.chat_result(0, ResultView::Error("Taki kanał już jest."));
    assert!(s.sheet.open && !s.sheet.error.is_empty());
    s.event(Event::Key(Key::Escape), 0);
    assert!(!s.sheet.open);

    // A section is made the same way.
    let mut s = scoped(ADMIN, |s| s.open_section_create());
    s.event(Event::Text("Gry".into()), 0);
    s.event(Event::Key(Key::Enter), 0);
    assert!(s.take_action().is_some());
    s.event(Event::Key(Key::Escape), 0);
    click(&mut s, Hit::Reset);
    assert!(s.sheet.open);
    s.chat_result(
        0,
        ResultView::Admin(Panel::Access(Rules::Section(
            stellarr_client::chat_ops::admin::access::Section {
                id: "g2".into(),
                name: "Gry".into(),
            },
        ))),
    );
    assert!(!s.sheet.open);
    assert!(s.live.as_ref().unwrap().notice.contains("Gry"));
}

#[test]
fn an_earlier_dialogs_answer_leaves_a_new_one_alone() {
    // A channel's settings are saved, put back and closed before the answer.
    let mut s = scoped(ADMIN, |s| s.open_channel_settings("c1"));
    typed(&mut s, Hit::Field(1), "Wieczorne rozmowy");
    click(&mut s, Hit::Save);
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Admin(Request::Channel(_))))
    ));
    click(&mut s, Hit::Reset);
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
                s.sheet_act(Act::Role(Some("r-mod".into())));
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

/// A scene whose viewer has friends: Ala, not on the server, and Kuba,
/// already a member.
fn befriended(perms: &[&str]) -> ChatScene {
    let mut s = scene(1280, 800, perms, "me");
    s.social.list.friends = from_json(
        r#"[{"since":null,"user":{"id":"kuba","username":"kuba","displayName":"Kuba","presence":"online"}},
            {"since":null,"user":{"id":"ala","username":"ala","displayName":"Ala","presence":"idle"}}]"#,
    );
    s.roster_members(&from_json::<Vec<stellarr_client::Member>>(
        r#"[{"id":"me","displayName":"Ja","presence":"online"},{"id":"kuba","displayName":"Kuba","presence":"online"}]"#,
    ));
    s
}
fn invites(url: &str, expires: Option<&str>) -> ResultView {
    let expires = expires.map_or("null".into(), |at| format!("\"{at}\""));
    ResultView::Moderated(Moderated::Invites(from_json(&format!(
        r#"[{{"id":"i1","url":"{url}","uses":0,"createdByName":"Ja","expiresAt":{expires}}}]"#
    ))))
}
/// The invite dialog opened with its links read.
fn inviting(s: &mut ChatScene, answer: ResultView) {
    assert!(s.open_invite());
    assert_eq!(next(s), Some(Op::Moderate(Task::Invites)));
    s.chat_result(0, answer);
}
fn send_buttons(s: &ChatScene) -> Vec<(String, panes::Tone)> {
    s.blocks()
        .into_iter()
        .filter_map(|b| match b {
            Block::Item { buttons, .. } => Some(buttons),
            _ => None,
        })
        .flatten()
        .filter(|b| matches!(b.act, Act::SendInvite(_)))
        .map(|b| (b.label, b.tone))
        .collect()
}

#[test]
fn the_invite_dialog_is_for_those_who_manage_the_server() {
    // Inviting alone is not enough, as on the web.
    let mut s = scene(1280, 800, MEMBER, "kuba");
    assert!(!s.open_invite());
    assert!(s.take_action().is_none() && !s.sheet.open);
    let mut s = befriended(&["manageServer"]);
    inviting(&mut s, invites("https://stellarr.test/invite/abc", None));
    assert_eq!(
        s.sheet_target().map(|t| (t.0, t.1)),
        Some((Scope::Invite, Pane::Room))
    );
    assert_eq!(s.bar_text().0, "Zaproś znajomych na serwer Ognisko");
    // The right goes away while it is open: the dialog goes with it.
    s.composer_permissions(vec!["viewChannel".into(), "createInvite".into()]);
    assert!(!s.sheet.open);
}

#[test]
fn friends_get_the_servers_link_one_by_one() {
    let mut s = befriended(&["manageServer"]);
    inviting(
        &mut s,
        invites(
            "https://stellarr.test/invite/abc",
            Some("2999-01-01T00:00:00Z"),
        ),
    );
    assert_eq!(s.bar_text().1, web!("invite.subtitle"));
    // Those not on the server first; a member is marked, not offered.
    let text = shown(&s);
    let (ala, kuba) = (text.find("Ala").unwrap(), text.find("Kuba").unwrap());
    assert!(ala < kuba && text.contains(web!("presence.idle")));
    assert!(s.blocks().into_iter().any(|b| matches!(b,
        Block::Item { title, tag: Some(t), buttons, .. }
            if title == "Kuba" && t == web!("invite.alreadyMember") && buttons.is_empty())));
    assert_eq!(s.search_hint(), web!("invite.searchPlaceholder"));
    assert!(
        text.contains(web!("invite.linkLabel"))
            && text.contains("https://stellarr.test/invite/abc")
    );
    assert!(text.contains(web!("invite.linkNote")) && text.contains("Link wygasa za"));
    press(&mut s, |a| matches!(a, Act::SendInvite(id) if id == "ala"));
    assert_eq!(
        next(&mut s),
        Some(Op::Moderate(Task::SendInvite("i1".into(), "ala".into())))
    );
    assert_eq!(
        send_buttons(&s),
        [(web!("invite.sending").to_owned(), panes::Tone::Soft(false))]
    );
    s.sheet_act(Act::SendInvite("ala".into()));
    assert!(next(&mut s).is_none(), "one invitation at a time");
    s.chat_result(0, ResultView::Done);
    assert_eq!(
        send_buttons(&s),
        [(web!("invite.sent").to_owned(), panes::Tone::Sent)]
    );
    s.sheet_act(Act::SendInvite("ala".into()));
    assert!(next(&mut s).is_none(), "sent once");
    typed(&mut s, Hit::Query, "zzz");
    assert!(shown(&s).contains(web!("invite.noMatches")));
    // Closing forgets who was invited.
    s.close_server_settings();
    inviting(&mut s, invites("https://stellarr.test/invite/abc", None));
    assert_eq!(
        send_buttons(&s),
        [(web!("invite.button").to_owned(), panes::Tone::Soft(true))]
    );
    assert!(shown(&s).contains(web!("invite.expiresNever")));
}

#[test]
fn a_short_dialogs_title_wraps_where_settings_cut_theirs() {
    use stellarr_ui::text::width;
    let mut s = befriended(&["manageServer"]);
    s.resize(320, 680);
    let i = s.shell.server;
    s.shell.servers[i] = "Klub miłośników planszówek i długich wieczorów".into();
    inviting(&mut s, invites("https://stellarr.test/invite/abc", None));
    // `.am-head`: every word of the title and the sentence stays, on as many
    // lines as they need, clear of the close button.
    let f = s.sheet_frame();
    let words = |size: u32| {
        f.head
            .iter()
            .filter(|l| l.3 == size)
            .map(|l| l.2.as_str())
            .collect::<Vec<_>>()
    };
    let title = words(20);
    assert!(title.len() > 1, "{title:?}");
    assert_eq!(title.join(" "), s.invite_title());
    let detail = words(13);
    assert_eq!(detail.join(" "), s.invite_detail());
    for (x, y, line, size, _) in &f.head {
        assert!(!line.contains('…'));
        assert!(*x + width(line, *size) as i32 <= f.bar.x + f.bar.width as i32 - 56);
        assert!(*y + *size as i32 <= f.bar.y + f.bar.height as i32);
    }
    // The bar grows by the added lines and the body starts under it.
    assert_eq!(
        f.bar.height,
        68 + (title.len() as u32 - 1) * 25 + (detail.len() as u32 - 1) * 19
    );
    assert_eq!(f.main.y, f.bar.y + f.bar.height as i32);
    // Settings keep one line each, cut as the web's settings bar cuts it.
    s.sheet_act(Act::CloseDialog);
    assert!(s.open_server_settings(Pane::Room));
    let f = s.sheet_frame();
    assert!(f.head.is_empty());
    assert_eq!(f.bar.height, 68);
}

#[test]
fn find_servers_centres_its_head_as_on_the_web() {
    let s = discovering(1280, 800);
    let f = s.sheet_frame();
    let middle = f.bar.x + f.bar.width as i32 / 2;
    assert_eq!(f.head.len(), 2);
    for (x, _, line, size, _) in &f.head {
        let w = stellarr_ui::text::width(line, *size) as i32;
        assert!((x + w / 2 - middle).abs() <= 1, "{line} is off centre");
    }
    assert_eq!(f.head[0].3, 25);
    assert_eq!(f.bar.height, 90);
}

#[test]
fn invite_faces_carry_the_web_status_dot() {
    let mut s = scene(1280, 800, &["manageServer"], "me");
    s.social.list.friends = from_json(
        r#"[{"since":null,"user":{"id":"ada","username":"ada","displayName":"Ada","presence":"online"}},
            {"since":null,"user":{"id":"bea","username":"bea","displayName":"Bea","presence":"idle"}},
            {"since":null,"user":{"id":"cyr","username":"cyr","displayName":"Cyr","presence":"dnd"}},
            {"since":null,"user":{"id":"dan","username":"dan","displayName":"Dan","presence":"offline"}}]"#,
    );
    inviting(&mut s, invites("https://stellarr.test/invite/abc", None));
    let faces: Vec<(Rect, String)> = s
        .sheet_frame()
        .paint
        .into_iter()
        .filter_map(|p| match p {
            frame::Paint::Mark(r, panes::Mark::Person(_, presence)) => Some((r, presence)),
            _ => None,
        })
        .collect();
    let presences: Vec<&str> = faces.iter().map(|(_, p)| p.as_str()).collect();
    assert_eq!(presences, ["online", "idle", "dnd", "offline"]);
    let mut surface = Surface::new(1280, 800);
    s.draw(&mut surface);
    let (t, panel) = (s.appearance.tones, s.appearance.colors[1]);
    // The middle of each dot: a disc, a bitten disc, a disc under its bar
    // and the hollow of a ring.
    for ((r, _), color) in
        faces
            .iter()
            .zip([t.presence_online, t.presence_idle, t.presence_dnd, panel])
    {
        let (x, y) = (r.x + 2 + 30, r.y + 2 + 30);
        let at = (y as usize * 1280 + x as usize) * 4;
        assert_eq!(surface.pixels()[at..at + 3], [color.r, color.g, color.b]);
    }
}

#[test]
fn a_link_revoked_elsewhere_is_read_again_and_can_be_made_anew() {
    let mut s = befriended(&["manageServer"]);
    inviting(&mut s, invites("https://stellarr.test/invite/abc", None));
    s.sheet_act(Act::SendInvite("ala".into()));
    assert!(next(&mut s).is_some());
    s.chat_result(0, ResultView::Error("Zaproszenie już nie jest dostępne."));
    assert!(shown(&s).contains(web!("invite.sendFailed")));
    assert_eq!(next(&mut s), Some(Op::Moderate(Task::Invites)));
    s.chat_result(0, ResultView::Moderated(Moderated::Invites(vec![])));
    // No link: nobody can be sent one, and a new one is offered.
    assert_eq!(
        send_buttons(&s),
        [(web!("invite.button").to_owned(), panes::Tone::Soft(false))]
    );
    s.sheet_act(Act::SendInvite("ala".into()));
    assert!(next(&mut s).is_none());
    assert!(s.blocks().into_iter().any(|b| matches!(b,
        Block::Foot(note, buttons) if note == web!("invite.noLink")
            && buttons[0].label == web!("settings.newInvite"))));
    press(&mut s, |a| *a == Act::CreateInvite);
    assert_eq!(next(&mut s), Some(Op::Moderate(Task::CreateInvite)));
    s.chat_result(0, ResultView::Error("Brak uprawnień."));
    assert!(shown(&s).contains(web!("invite.createFailed")));
    press(&mut s, |a| *a == Act::CreateInvite);
    assert_eq!(next(&mut s), Some(Op::Moderate(Task::CreateInvite)));
    s.chat_result(
        0,
        ResultView::Moderated(Moderated::Created(from_json(
            r#"{"id":"i2","url":"https://stellarr.test/invite/new","uses":0,"createdByName":"Ja","expiresAt":null}"#,
        ))),
    );
    let text = shown(&s);
    assert!(
        text.contains("https://stellarr.test/invite/new")
            && !text.contains(web!("invite.createFailed"))
    );
    assert_eq!(
        send_buttons(&s),
        [(web!("invite.button").to_owned(), panes::Tone::Soft(true))]
    );
}

#[test]
fn the_link_is_copied_and_a_local_one_gives_its_code() {
    let mut s = scene(1280, 800, ADMIN, "me");
    inviting(&mut s, invites("http://localhost:8080/invite/abc", None));
    // No friends: the dialog is the link alone.
    assert_eq!(s.bar_text().1, web!("invite.subtitleAlone"));
    assert!(!s.blocks().into_iter().any(|b| matches!(b, Block::Search)));
    let text = shown(&s);
    assert!(
        text.contains(web!("auth.invite.codeLabel"))
            && text.contains(web!("auth.setup.localInvite"))
    );
    press(&mut s, |a| matches!(a, Act::Copy(_)));
    assert_eq!(s.take_action(), Some(Action::Copy("abc".into())));
    assert!(button_labels(&s).contains(&web!("invite.copied").to_owned()));
    // The next frame starts the label's wait and the window sleeps
    // until it ends, as the web's timer does.
    assert_eq!(s.invite_deadline(), Some(0));
    s.invite_tick(5_000);
    assert_eq!(s.invite_deadline(), Some(6_400));
    assert!(s.next_frame().is_some_and(|t| t <= 6_400));
    s.invite_tick(6_399);
    assert!(button_labels(&s).contains(&web!("invite.copied").to_owned()));
    s.invite_tick(6_400);
    assert!(button_labels(&s).contains(&web!("invite.copy").to_owned()));
    assert_eq!(s.invite_deadline(), None);
}

#[test]
fn bans_share_the_member_menu_path_and_its_menu_stays_shut() {
    let mut s = opened(1280, 800, ADMIN, "owner", Pane::Members);
    click(&mut s, Hit::Act(Act::Ban("kuba".into(), "Kuba".into())));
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
fn exceptions_editor_survives_a_failed_save_without_role_access() {
    let perms = &["manageChannels"];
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
    press(
        &mut s,
        |a| matches!(a, Act::Role(Some(id)) if id == "r-mod"),
    );
    click(&mut s, Hit::Act(Act::Grant("connect", 1)));
    click(&mut s, Hit::Save);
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
    assert_eq!(s.sheet.role, Some(Some("r-mod".into())));
    assert!(s.sheet.dirty() && !s.sheet.error.is_empty());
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

#[test]
fn webhooks_issue_an_address_once_and_edit_in_place() {
    // Integrations are the owner's.
    let s = opened(1280, 800, ADMIN, "me", Pane::Overview);
    assert!(!s.pane_offered(Pane::Webhooks));
    let mut s = opened(1280, 800, ADMIN, "owner", Pane::Overview);
    click(&mut s, Hit::Nav(Pane::Webhooks));
    assert!(shown(&s).contains(web!("srv.webhooks.loading")));
    assert_eq!(hook_sent(&mut s), Some(webhooks::Action::List));
    s.chat_result(0, hooks_listed(1));
    assert!(shown(&s).contains("Testy") && shown(&s).contains("#ogólny"));

    // A new webhook: its name is checked here first.
    typed(&mut s, Hit::Field(LOOSE), &"x".repeat(65));
    assert_eq!(s.sheet.field(LOOSE).unwrap().body.len(), 64);
    typed(&mut s, Hit::Field(LOOSE), "  ");
    press(&mut s, |a| *a == Act::CreateHook);
    assert!(!s.sheet.error.is_empty());
    assert!(s.take_action().is_none());
    typed(&mut s, Hit::Field(LOOSE), "Deploy");
    assert!(!s.sheet.dirty(), "no save bar for a pane's own fields");
    s.event(Event::Key(Key::Enter), 0);
    assert_eq!(
        hook_sent(&mut s),
        Some(webhooks::Action::Create("c1".into(), "Deploy".into()))
    );
    s.chat_result(
        0,
        ResultView::Admin(Panel::Webhooks(webhooks::View::Issued(
            hook("h2", "Deploy"),
            Secret::new(HOOK_URL.into()),
        ))),
    );
    let text = shown(&s);
    assert!(text.contains("Deploy") && text.contains("api/webhooks/h2/"));
    assert!(!text.contains("sekretny"), "the secret is never drawn");
    assert!(s.sheet.field(LOOSE).unwrap().body.is_empty());
    // At the limit the form gives way to a note.
    assert!(
        !s.blocks()
            .iter()
            .any(|b| matches!(b, Block::Row(_, _, Control::Input(i, _)) if *i == LOOSE))
    );
    press(&mut s, |a| *a == Act::CopyHook);
    assert_eq!(s.take_action(), Some(Action::Copy(HOOK_URL.into())));
    assert!(shown(&s).contains(web!("invite.copied")) || s.blocks().iter().any(|b| matches!(b, Block::Head(v) if v.iter().any(|x| x.label == web!("invite.copied")))));
    press(&mut s, |a| *a == Act::CloseIssued);
    assert!(s.sheet.issued.is_none());

    // Renamed in its row.
    press(&mut s, |a| *a == Act::RenameHook("h1".into()));
    assert_eq!(s.sheet.focus, Some(Hit::Field(LOOSE + 1)));
    s.event(Event::Key(Key::SelectAll), 0);
    s.event(Event::Text("CI".into()), 0);
    s.event(Event::Key(Key::Enter), 0);
    assert!(matches!(
        hook_sent(&mut s),
        Some(webhooks::Action::Rename(h, name)) if h.id == "h1" && name == "CI"
    ));
    s.chat_result(0, ResultView::Admin(Panel::Webhooks(webhooks::View::Saved)));
    assert!(s.sheet.renaming.is_none());
    assert_eq!(hook_sent(&mut s), Some(webhooks::Action::List));
    s.chat_result(0, hooks_listed(2));

    // Rotating asks first and shows the new address the same way.
    press(&mut s, |a| *a == Act::RotateHook("h1".into()));
    assert!(s.take_action().is_none());
    click(&mut s, Hit::Yes);
    assert!(matches!(hook_sent(&mut s), Some(webhooks::Action::Rotate(h)) if h.id == "h1"));
    s.chat_result(
        0,
        ResultView::Admin(Panel::Webhooks(webhooks::View::Issued(
            hook("h1", "Testy"),
            Secret::new(HOOK_URL.replace("h2", "h1")),
        ))),
    );
    assert!(s.sheet.issued.as_ref().unwrap().rotated);
    // Deleting it drops its address from the screen at once.
    press(&mut s, |a| *a == Act::DeleteHook("h1".into()));
    click(&mut s, Hit::Yes);
    assert!(s.sheet.issued.is_none());
    assert!(!shown(&s).contains("Testy"));
    assert!(matches!(hook_sent(&mut s), Some(webhooks::Action::Delete(h)) if h.id == "h1"));

    // A webhook deleted elsewhere: the API refuses, the sheet says so and
    // reads the list again.
    s.chat_result(0, ResultView::Error("Webhook zmienił się. Odśwież listę."));
    assert!(!s.sheet.error.is_empty());
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Admin(Request::Sheet)))
    ));
    s.chat_result(0, ResultView::Admin(Panel::Sheet(full(ADMIN))));
    assert_eq!(hook_sent(&mut s), Some(webhooks::Action::List));
    s.chat_result(0, hooks_listed(1));
    assert!(shown(&s).contains("Testy"));

    // Leaving the pane drops what was typed and any address shown.
    typed(&mut s, Hit::Field(LOOSE), "Nowy");
    click(&mut s, Hit::Nav(Pane::Overview));
    assert!(s.sheet.loose.is_empty() && s.sheet.issued.is_none());
}

/// The sheet as read after Ola handed the server to Kuba elsewhere.
fn handed_to_kuba() -> Box<Context> {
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

#[test]
fn ownership_moved_elsewhere_drops_a_shown_address() {
    let mut s = opened(1280, 800, ADMIN, "owner", Pane::Webhooks);
    typed(&mut s, Hit::Field(LOOSE), "Deploy");
    press(&mut s, |a| *a == Act::CreateHook);
    assert!(hook_sent(&mut s).is_some());
    s.chat_result(
        0,
        ResultView::Admin(Panel::Webhooks(webhooks::View::Issued(
            hook("h2", "Deploy"),
            Secret::new(HOOK_URL.into()),
        ))),
    );
    assert!(s.sheet.issued.is_some());
    // The next read of the sheet names Kuba as the owner.
    s.reload_sheet();
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Admin(Request::Sheet)))
    ));
    s.chat_result(0, ResultView::Admin(Panel::Sheet(handed_to_kuba())));
    assert!(!s.pane_offered(Pane::Webhooks));
    assert_eq!(s.sheet.pane, Pane::Overview);
    assert!(s.sheet.issued.is_none() && !s.sheet.error.is_empty());
    assert!(!shown(&s).contains("api/webhooks/h2/"));
}

#[test]
fn webhooks_channel_is_picked_from_text_channels() {
    let mut s = opened(1280, 800, ADMIN, "owner", Pane::Webhooks);
    let two = ResultView::Admin(Panel::Webhooks(webhooks::View::List(
        from_json(r#"{"webhooks":[],"enabled":true,"limit":5}"#),
        from_json(
            r#"[{"id":"c1","name":"ogólny","topic":"","kind":"text"},
                {"id":"c3","name":"ogłoszenia","topic":"","kind":"text"}]"#,
        ),
    )));
    s.refresh_hooks();
    s.flush_sheet();
    s.take_action();
    s.chat_result(0, two);
    choose(&mut s, hooks::HOOK_ROOM, |o| o.label == "#ogłoszenia");
    assert!(shown(&s).contains("#ogłoszenia"));
    typed(&mut s, Hit::Field(LOOSE), "Ogłoszenia");
    press(&mut s, |a| *a == Act::CreateHook);
    assert_eq!(
        hook_sent(&mut s),
        Some(webhooks::Action::Create("c3".into(), "Ogłoszenia".into()))
    );
    // Off on the instance: a note, no form.
    let off = ResultView::Admin(Panel::Webhooks(webhooks::View::List(
        from_json(r#"{"webhooks":[],"enabled":false,"limit":5}"#),
        vec![],
    )));
    s.chat_result(0, ResultView::Error("x"));
    s.take_action();
    s.chat_result(0, ResultView::Admin(Panel::Sheet(full(ADMIN))));
    s.take_action();
    s.chat_result(0, off);
    assert!(shown(&s).contains(web!("srv.webhooks.off")));
    assert!(
        !s.blocks()
            .iter()
            .any(|b| matches!(b, Block::Row(_, _, Control::Input(..))))
    );
}

#[test]
fn a_bot_view_closes_when_the_bot_or_the_ownership_goes() {
    let mut s = opened(1280, 800, ADMIN, "owner", Pane::Bots);
    // Pogoda leaves the catalogue while its review is open: the refusal
    // reads the list again and the review closes.
    press(&mut s, |a| *a == Act::BotOpen("pogoda".into()));
    press(&mut s, |a| *a == Act::BotRoom("c1".into()));
    press(&mut s, |a| *a == Act::BotInstall);
    assert!(bot_sent(&mut s).is_some());
    s.chat_result(0, ResultView::Error("Dane bota lub kanałów zmieniły się."));
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Admin(Request::Sheet)))
    ));
    s.chat_result(0, ResultView::Admin(Panel::Sheet(full(ADMIN))));
    assert_eq!(bot_sent(&mut s), Some(bots::Action::List));
    let ResultView::Admin(Panel::Bots(list)) = catalogue(false, false) else {
        unreachable!()
    };
    let mut list = Arc::into_inner(list).unwrap();
    list.bots.retain(|e| e.app.id != "pogoda");
    s.chat_result(0, ResultView::Admin(Panel::Bots(Arc::new(list))));
    assert!(s.sheet.bots.open.is_none() && !shown(&s).contains("Pogoda"));

    // The server is handed to Kuba elsewhere while a review is open.
    press(&mut s, |a| *a == Act::BotOpen("kostka".into()));
    s.reload_sheet();
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Admin(Request::Sheet)))
    ));
    s.chat_result(0, ResultView::Admin(Panel::Sheet(handed_to_kuba())));
    assert_eq!(s.sheet.pane, Pane::Overview);
    assert!(s.sheet.bots.open.is_none() && !s.sheet.error.is_empty());
}

#[test]
fn bots_install_after_review_and_manage_what_waits() {
    let s = opened(1280, 800, ADMIN, "me", Pane::Overview);
    assert!(!s.pane_offered(Pane::Bots));
    let mut s = opened(1280, 800, ADMIN, "owner", Pane::Overview);
    click(&mut s, Hit::Nav(Pane::Bots));
    assert!(shown(&s).contains(web!("srv.bots.loading")));
    assert_eq!(bot_sent(&mut s), Some(bots::Action::List));
    s.chat_result(0, catalogue(false, true));
    assert!(shown(&s).contains("Kostka") && shown(&s).contains(web!("srv.bots.state.none")));

    // The review starts with no channel ticked and needs one.
    press(&mut s, |a| *a == Act::BotOpen("kostka".into()));
    let text = shown(&s);
    assert!(text.contains("Instalacja") && text.contains("rzuc") && text.contains("Ile ścianek"));
    press(&mut s, |a| *a == Act::BotInstall);
    assert!(!s.sheet.error.is_empty() && s.take_action().is_none());
    press(&mut s, |a| *a == Act::BotRoom("c1".into()));
    press(&mut s, |a| *a == Act::BotInstall);
    assert!(matches!(
        bot_sent(&mut s),
        Some(bots::Action::Apply { app, change: bots::ChangeSet::Install(rooms), .. })
            if app == "kostka" && rooms == ["c1"]
    ));
    s.chat_result(0, catalogue(true, true));
    assert!(s.sheet.bots.open.is_none());
    assert!(shown(&s).contains("zainstalowany"));

    // What waits on an installed bot: the operator and the revision.
    press(&mut s, |a| *a == Act::BotOpen("pogoda".into()));
    assert_eq!(s.sheet.bots.rooms, ["c1"]);
    let text = shown(&s);
    assert!(text.contains(web!("srv.bots.operator.title")) && text.contains("/prognoza"));
    press(&mut s, |a| *a == Act::BotAcceptVersion);
    assert!(matches!(
        bot_sent(&mut s),
        Some(bots::Action::Apply {
            change: bots::ChangeSet::AcceptVersion,
            ..
        })
    ));
    // The bot changed meanwhile: nothing is accepted and the list is read
    // again.
    s.chat_result(0, ResultView::Error("Dane bota lub kanałów zmieniły się."));
    assert!(!s.sheet.error.is_empty());
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Admin(Request::Sheet)))
    ));
    s.chat_result(0, ResultView::Admin(Panel::Sheet(full(ADMIN))));
    assert_eq!(bot_sent(&mut s), Some(bots::Action::List));
    s.chat_result(0, catalogue(true, true));
    assert!(
        s.sheet.bots.done.is_none(),
        "nothing said done after a refusal"
    );

    // Unticking every channel is allowed and saved as is.
    press(&mut s, |a| *a == Act::BotRoom("c1".into()));
    assert!(shown(&s).contains(web!("srv.bots.manage.channelsEmpty")));
    press(&mut s, |a| *a == Act::BotChannels);
    assert!(matches!(
        bot_sent(&mut s),
        Some(bots::Action::Apply { change: bots::ChangeSet::Channels(rooms), .. }) if rooms.is_empty()
    ));
    s.chat_result(0, catalogue(true, true));

    // Uninstalling asks first.
    press(&mut s, |a| *a == Act::BotUninstall);
    assert!(s.take_action().is_none());
    click(&mut s, Hit::Yes);
    assert!(matches!(
        bot_sent(&mut s),
        Some(bots::Action::Apply {
            change: bots::ChangeSet::Remove,
            ..
        })
    ));
    s.chat_result(0, catalogue(true, false));
    assert!(s.sheet.bots.open.is_none() && shown(&s).contains("odinstalowany"));

    // Escape leaves a bot's view, not the sheet.
    press(&mut s, |a| *a == Act::BotOpen("kostka".into()));
    s.event(Event::Key(Key::Escape), 0);
    assert!(s.sheet.open && s.sheet.bots.open.is_none());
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
fn carry(s: &mut ChatScene, from: Sort, to: Sort, after: bool) {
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

use stellarr_client::voice::board::{
    Edit as SoundEdit, Pcm, Request as BoardOp, Source as Recording, View as BoardView, Waveform,
};
fn wave(seconds: f64) -> ResultView {
    ResultView::Waveform(Box::new(Waveform {
        duration: seconds,
        peaks: vec![0.5; 96],
        pcm: Pcm::from_samples(vec![0.; (seconds * 48_000.) as usize]),
    }))
}
fn board_sent(s: &mut ChatScene) -> Option<BoardOp> {
    match next(s) {
        Some(Op::Board(r)) => Some(*r),
        _ => None,
    }
}
fn board_of(ids: &[&str], manage: bool) -> stellarr_client::voice::board::Board {
    let sounds: Vec<String> = ids
        .iter()
        .map(|id| {
            format!(
                r#"{{"id":"{id}","name":"Dźwięk {id}","glyph":"👏","url":"/assets/a","durationSeconds":2.0,"trimStartSeconds":0.0,"trimEndSeconds":1.5}}"#
            )
        })
        .collect();
    from_json(&format!(
        r#"{{"sounds":[{}],"settings":{{"everyoneCanPlay":true,"rateLimited":false}},"canManage":{manage},"canPlay":true}}"#,
        sounds.join(",")
    ))
}
/// Answers a board write with the board the server holds now.
fn sounds_answer(s: &mut ChatScene, ids: &[&str], manage: bool) {
    let board = board_of(ids, manage);
    s.chat_result(0, ResultView::Board(Box::new(BoardView::Board(board))));
}
/// Reads the sheet again, its board holding these sounds.
fn reread_sounds(s: &mut ChatScene, ids: &[&str], manage: bool) {
    s.reload_sheet();
    assert!(matches!(next(s), Some(Op::Admin(Request::Sheet))));
    answer_sheet(s, ids, manage);
}
fn answer_sheet(s: &mut ChatScene, ids: &[&str], manage: bool) {
    let mut c = full(ADMIN);
    c.board = Some(board_of(ids, manage));
    s.chat_result(0, ResultView::Admin(Panel::Sheet(c)));
}
fn page_open(s: &ChatScene) -> bool {
    s.blocks().iter().any(|b| matches!(b, Block::Clip { .. }))
}

#[test]
fn soundboard_rows_follow_management() {
    let mut s = opened(1280, 800, ADMIN, "owner", Pane::Sounds);
    let text = shown(&s);
    assert!(text.contains("Brawa") && text.contains("1,5 s"), "{text}");
    for wanted in [
        Act::PlaySound("b1".into()),
        Act::EditSound("b1".into()),
        Act::RemoveSound("b1".into(), "Brawa".into()),
        Act::AddSound,
        Act::Rules(false, false),
    ] {
        act(&s, |a| *a == wanted);
    }
    assert!(
        s.sheet_frame()
            .rect(&Hit::Grip(Sort::Sound("b1".into())))
            .is_some()
    );
    // Without management the list is read only, as on the web.
    reread_sounds(&mut s, &["b1"], false);
    let f = s.sheet_frame();
    assert!(f.rect(&Hit::Grip(Sort::Sound("b1".into()))).is_none());
    let acts: Vec<_> = f
        .targets
        .iter()
        .filter_map(|(_, h, _)| match h {
            Hit::Act(a) => Some(a.clone()),
            _ => None,
        })
        .collect();
    assert!(acts.contains(&Act::PlaySound("b1".into())));
    assert!(!acts.iter().any(|a| matches!(
        a,
        Act::EditSound(_) | Act::RemoveSound(..) | Act::AddSound | Act::Rules(..)
    )));
    assert!(shown(&s).contains(web!("settings.soundboardUnsupported")));
    // Removing asks first, with the web's copy.
    reread_sounds(&mut s, &["b1"], true);
    click(
        &mut s,
        Hit::Act(Act::RemoveSound("b1".into(), "Dźwięk b1".into())),
    );
    let q = s.sheet.confirm.as_ref().unwrap();
    assert_eq!(q.title, web!("settings.deleteSoundTitle"));
    assert!(q.detail.contains("Dźwięk b1") && q.detail.contains("1,5 s"));
    click(&mut s, Hit::Yes);
    assert!(matches!(board_sent(&mut s), Some(BoardOp::Remove(id)) if id == "b1"));
}

#[test]
fn a_new_sound_is_read_trimmed_and_created() {
    let mut s = opened(1280, 800, ADMIN, "owner", Pane::Sounds);
    click(&mut s, Hit::Act(Act::AddSound));
    assert_eq!(s.take_action(), Some(Action::BrowseSound));
    let path = PathBuf::from("/tmp/Długi klakson.wav");
    s.sound_selected(path.clone());
    assert!(matches!(
        next(&mut s),
        Some(Op::Waveform(Recording::File(p))) if p == path
    ));
    assert!(!page_open(&s), "the page waits for the recording");
    s.chat_result(0, wave(20.));
    assert!(page_open(&s));
    let d = s.sheet.sound.as_ref().unwrap();
    assert_eq!((d.start, d.end, d.glyph.as_str()), (0., 15., "🔊"));
    assert_eq!(s.sheet.loose[0].body, "Długi klakson");
    // The end cannot pass fifteen seconds after the start.
    click(&mut s, Hit::Trim(sounds::Edge::End));
    for _ in 0..3 {
        s.event(Event::Key(Key::Right), 0);
    }
    assert_eq!(s.sheet.sound.as_ref().unwrap().end, 15.);
    click(&mut s, Hit::Trim(sounds::Edge::Start));
    for _ in 0..4 {
        s.event(Event::Key(Key::Right), 0);
    }
    let d = s.sheet.sound.as_ref().unwrap();
    assert!((d.start - 0.2).abs() < 1e-9 && d.end == 15.);
    typed(&mut s, Hit::Field(LOOSE), "Klakson");
    click(&mut s, Hit::Act(Act::SaveSound));
    match board_sent(&mut s) {
        Some(BoardOp::Create(p, edit)) => {
            assert_eq!(p, path);
            assert_eq!(
                edit,
                SoundEdit {
                    name: "Klakson".into(),
                    glyph: "🔊".into(),
                    start_ms: 200,
                    end_ms: 15_000
                }
            );
        }
        other => panic!("unexpected {other:?}"),
    }
    // A refusal keeps the page with the web's message.
    s.chat_result(0, ResultView::Error("Koniec wykracza poza czas nagrania."));
    assert!(page_open(&s));
    assert_eq!(s.sheet.error, web!("settings.soundSaveFailed"));
    assert!(matches!(next(&mut s), Some(Op::Admin(Request::Sheet))));
    s.chat_result(0, ResultView::Admin(Panel::Sheet(full(ADMIN))));
    assert!(page_open(&s), "a new sound has nothing to lose");
    click(&mut s, Hit::Act(Act::SaveSound));
    assert!(board_sent(&mut s).is_some());
    sounds_answer(&mut s, &["b1", "b2"], true);
    assert!(s.sheet.sound.is_none() && !page_open(&s));
    assert!(shown(&s).contains("Dźwięk b2"));
}

#[test]
fn a_sound_that_cannot_be_read_leaves_the_list_with_why() {
    let mut s = opened(1280, 800, ADMIN, "owner", Pane::Sounds);
    s.sound_selected(PathBuf::from("/tmp/zepsuty.mp3"));
    assert!(next(&mut s).is_some());
    s.chat_result(
        0,
        ResultView::Error("Nieobsługiwany lub uszkodzony dźwięk."),
    );
    assert!(s.sheet.sound.is_none());
    assert_eq!(s.sheet.error, web!("settings.soundReadFailed"));
    click(&mut s, Hit::Act(Act::EditSound("b1".into())));
    assert!(matches!(
        next(&mut s),
        Some(Op::Waveform(Recording::Sound(id))) if id == "b1"
    ));
    s.chat_result(0, ResultView::Error("Brak dostępu."));
    assert_eq!(s.sheet.error, web!("settings.soundWaveformFailed"));
    // A file chosen without management is ignored.
    reread_sounds(&mut s, &["b1"], false);
    s.sound_selected(PathBuf::from("/tmp/a.wav"));
    assert!(s.sheet.sound.is_none() && next(&mut s).is_none());
}

#[test]
fn editing_trims_a_saved_sound_and_closes_when_it_goes() {
    let mut s = opened(1280, 800, ADMIN, "owner", Pane::Sounds);
    click(&mut s, Hit::Act(Act::EditSound("b1".into())));
    assert!(next(&mut s).is_some());
    s.chat_result(0, wave(2.));
    let d = s.sheet.sound.as_ref().unwrap();
    assert_eq!((d.start, d.end, d.glyph.as_str()), (0., 1.5, "👏"));
    assert_eq!(s.sheet.loose[0].body, "Brawa");
    // The kept stretch moves whole and stays inside the recording.
    let plot = s.sheet_frame().wave.unwrap();
    let (r, _) = s
        .sheet_frame()
        .rect(&Hit::Trim(sounds::Edge::Selection))
        .unwrap();
    let y = r.y + r.height as i32 / 2;
    s.event(Event::Move(r.x + 10, y), 0);
    s.event(Event::Down, 0);
    s.event(Event::Move(plot.x + plot.width as i32 + 40, y), 0);
    s.event(Event::Up, 0);
    let d = s.sheet.sound.as_ref().unwrap();
    assert!((d.start - 0.5).abs() < 1e-9 && (d.end - 2.).abs() < 1e-9);
    // Dragging the start past the end keeps the shortest clip.
    let (r, _) = s
        .sheet_frame()
        .rect(&Hit::Trim(sounds::Edge::Start))
        .unwrap();
    s.event(Event::Move(r.x + 9, y), 0);
    s.event(Event::Down, 0);
    s.event(Event::Move(plot.x + plot.width as i32, y), 0);
    s.event(Event::Up, 0);
    let d = s.sheet.sound.as_ref().unwrap();
    assert!((d.end - d.start - 0.15).abs() < 1e-9);
    click(&mut s, Hit::Act(Act::SaveSound));
    assert!(matches!(
        board_sent(&mut s),
        Some(BoardOp::Change(id, e)) if id == "b1" && e.start_ms == 1850 && e.end_ms == 2000
    ));
    s.chat_result(0, ResultView::Error("Nie znaleziono."));
    assert_eq!(s.sheet.error, web!("settings.soundSaveFailed"));
    // Deleted elsewhere: the read after the refusal closes the page and
    // says why.
    assert!(matches!(next(&mut s), Some(Op::Admin(Request::Sheet))));
    let mut gone = full(ADMIN);
    gone.board.as_mut().unwrap().sounds.clear();
    s.chat_result(0, ResultView::Admin(Panel::Sheet(gone)));
    assert!(s.sheet.sound.is_none());
    assert!(
        s.sheet
            .error
            .contains(tr!("usunięto", "deleted", "gelöscht"))
    );
}

#[test]
fn losing_management_or_leaving_closes_the_sound_page() {
    let mut s = opened(1280, 800, ADMIN, "owner", Pane::Sounds);
    click(&mut s, Hit::Act(Act::EditSound("b1".into())));
    assert!(next(&mut s).is_some());
    s.chat_result(0, wave(2.));
    reread_sounds(&mut s, &["b1"], false);
    assert!(s.sheet.sound.is_none() && s.sheet.loose.is_empty());
    reread_sounds(&mut s, &["b1"], true);
    click(&mut s, Hit::Act(Act::EditSound("b1".into())));
    assert!(next(&mut s).is_some());
    s.chat_result(0, wave(2.));
    // Escape and the back button return to the list; so does another pane.
    s.event(Event::Key(Key::Escape), 0);
    assert!(s.sheet.open && s.sheet.sound.is_none());
    click(&mut s, Hit::Act(Act::EditSound("b1".into())));
    assert!(next(&mut s).is_some());
    s.chat_result(0, wave(2.));
    click(&mut s, Hit::Back);
    assert!(s.sheet.sound.is_none());
    click(&mut s, Hit::Act(Act::EditSound("b1".into())));
    assert!(next(&mut s).is_some());
    s.chat_result(0, wave(2.));
    click(&mut s, Hit::Nav(Pane::Emoji));
    assert!(s.sheet.sound.is_none() && s.sheet.pane == Pane::Emoji);
}

#[test]
fn a_late_recording_never_lands_on_another_sound() {
    let mut s = opened(1280, 800, ADMIN, "owner", Pane::Sounds);
    reread_sounds(&mut s, &["b1", "b2"], true);
    s.sheet_act(Act::EditSound("b1".into()));
    assert!(next(&mut s).is_some());
    s.event(Event::Key(Key::Escape), 0);
    assert!(s.sheet.sound.is_none());
    // The next sound waits for the first read to finish.
    s.sheet_act(Act::EditSound("b2".into()));
    s.sound_selected(PathBuf::from("/tmp/a.wav"));
    assert!(s.sheet.sound.is_none() && next(&mut s).is_none());
    s.chat_result(0, wave(2.));
    assert!(s.sheet.sound.is_none() && s.sheet.queue.is_empty());
    s.sheet_act(Act::EditSound("b2".into()));
    assert!(matches!(
        next(&mut s),
        Some(Op::Waveform(Recording::Sound(id))) if id == "b2"
    ));
}

#[test]
fn closing_the_sheet_closes_the_symbol_grid() {
    let mut s = opened(1280, 800, ADMIN, "owner", Pane::Sounds);
    s.sheet_act(Act::EditSound("b1".into()));
    assert!(next(&mut s).is_some());
    s.chat_result(0, wave(2.));
    s.sheet_act(Act::SoundGlyph);
    assert!(s.emoji.is_open());
    s.close_server_settings();
    assert!(!s.sheet.open && !s.emoji.is_open());
}

#[test]
fn the_symbol_comes_from_the_emoji_grid() {
    let mut s = opened(1280, 800, ADMIN, "owner", Pane::Sounds);
    click(&mut s, Hit::Act(Act::EditSound("b1".into())));
    assert!(next(&mut s).is_some());
    s.chat_result(0, wave(2.));
    click(&mut s, Hit::Act(Act::SoundGlyph));
    assert!(s.sheet.sound.as_ref().unwrap().picking && s.emoji.is_open());
    s.event(Event::Text("uśmiech".into()), 0);
    s.event(Event::Key(Key::Enter), 0);
    assert_eq!(s.sheet.sound.as_ref().unwrap().glyph, "😀");
    assert!(!s.sheet.sound.as_ref().unwrap().picking);
    // Escape closes only the grid.
    click(&mut s, Hit::Act(Act::SoundGlyph));
    s.event(Event::Key(Key::Escape), 0);
    assert!(s.sheet.sound.is_some());
}

#[test]
fn sounds_move_by_their_handles_and_a_refusal_reads_again() {
    let mut s = opened(1280, 800, ADMIN, "owner", Pane::Sounds);
    reread_sounds(&mut s, &["b1", "b2", "b3"], true);
    let sound = |id: &str| Sort::Sound(id.into());
    carry(&mut s, sound("b3"), sound("b1"), false);
    assert!(matches!(
        board_sent(&mut s),
        Some(BoardOp::Order(ids)) if ids == ["b3", "b1", "b2"]
    ));
    let order: Vec<_> = s
        .sheet
        .board
        .as_ref()
        .unwrap()
        .sounds
        .iter()
        .map(|x| x.id.clone())
        .collect();
    assert_eq!(order, ["b3", "b1", "b2"], "shown at once");
    s.chat_result(0, ResultView::Error("Konflikt."));
    assert_eq!(s.sheet.error, web!("settings.soundOrderFailed"));
    assert!(matches!(next(&mut s), Some(Op::Admin(Request::Sheet))));
    // Dropping a sound where it is sends nothing; the keyboard moves it too.
    answer_sheet(&mut s, &["b1", "b2", "b3"], true);
    carry(&mut s, sound("b1"), sound("b1"), true);
    assert!(board_sent(&mut s).is_none());
    s.sheet.focus = Some(Hit::Grip(sound("b1")));
    s.event(Event::Text(" ".into()), 0);
    s.event(Event::Key(Key::Down), 0);
    s.event(Event::Text(" ".into()), 0);
    assert!(matches!(
        board_sent(&mut s),
        Some(BoardOp::Order(ids)) if ids == ["b2", "b1", "b3"]
    ));
}

#[test]
fn a_saved_sound_is_heard_from_its_row() {
    let mut s = opened(1280, 800, ADMIN, "owner", Pane::Sounds);
    click(&mut s, Hit::Act(Act::PlaySound("b1".into())));
    assert!(matches!(
        board_sent(&mut s),
        Some(BoardOp::Preview(id, true)) if id == "b1"
    ));
    s.chat_result(
        0,
        ResultView::Board(Box::new(BoardView::Preview(Pcm::from_samples(vec![
            0.;
            480
        ])))),
    );
    // Without the voice engine the clip cannot play.
    assert_eq!(s.sheet.error, web!("soundboard.playFailed"));
    assert!(s.sheet.queue.is_empty());
}

#[test]
fn a_clip_heard_in_a_call_stops_from_its_row_and_ends_on_time() {
    let mut s = opened(1280, 800, ADMIN, "owner", Pane::Sounds);
    let mut voice = stellarr_client::voice::fixture();
    voice.select(Some(0));
    s.voice = Some(voice);
    s.voice_update(stellarr_client::voice::Update::Connected(1));
    let hear = |s: &mut ChatScene| {
        click(s, Hit::Act(Act::PlaySound("b1".into())));
        assert!(matches!(
            board_sent(s),
            Some(BoardOp::Preview(id, true)) if id == "b1"
        ));
        s.chat_result(
            0,
            ResultView::Board(Box::new(BoardView::Preview(Pcm::from_samples(vec![
                0.;
                48_000
            ])))),
        );
    };
    hear(&mut s);
    // The call's output plays it, and its row can stop it, as on the web.
    assert!(s.sheet.error.is_empty(), "{}", s.sheet.error);
    let row = |s: &ChatScene| s.sheet.playing.as_ref().and_then(|p| p.id.clone());
    assert_eq!(row(&s).as_deref(), Some("b1"));
    let stop = |s: &ChatScene| {
        s.blocks().into_iter().any(|b| {
            matches!(b, Block::Sorted(_, row) if matches!(row.as_ref(),
            Block::Item { buttons, .. } if buttons.iter().any(|b| {
                b.label == web!("settings.soundPreviewStop")
                    && b.act == Act::PlaySound("b1".into())
            })))
        })
    };
    assert!(stop(&s));
    // The window sleeps until the clip's second is over.
    assert_eq!(s.sound_deadline(), Some(0));
    s.sound_tick(5_000);
    let due = s.sound_deadline().unwrap();
    assert!((5_900..=6_001).contains(&due), "{due}");
    assert!(s.next_frame().is_some_and(|t| t <= due));
    click(&mut s, Hit::Act(Act::PlaySound("b1".into())));
    assert_eq!(row(&s), None);
    assert!(
        board_sent(&mut s).is_none(),
        "stopping asks the server nothing"
    );
    // Heard again, it ends by itself once its second is over.
    hear(&mut s);
    s.sheet.playing.as_mut().unwrap().ends = std::time::Instant::now();
    s.sound_tick(9_000);
    assert_eq!(row(&s), None);
    assert_eq!(s.sound_deadline(), None);
}

#[test]
#[ignore = "writes soundboard previews to STELLARR_PREVIEW_DIR"]
fn preview_sound_page() {
    use std::io::Write;
    let dir = std::path::PathBuf::from(std::env::var_os("STELLARR_PREVIEW_DIR").unwrap());
    for (w, h) in [(320, 680), (680, 760), (1280, 800)] {
        for (name, picking) in [("list", false), ("page", false), ("symbol", true)] {
            let mut s = opened(w, h, ADMIN, "owner", Pane::Sounds);
            reread_sounds(&mut s, &["b1", "b2", "b3"], true);
            if name != "list" {
                s.sound_selected(PathBuf::from("/tmp/Długi klakson.wav"));
                assert!(next(&mut s).is_some());
                let peaks = (0..96)
                    .map(|i| 0.1 + ((i * 37) % 90) as f32 / 100.)
                    .collect();
                s.chat_result(
                    0,
                    ResultView::Waveform(Box::new(Waveform {
                        duration: 20.,
                        peaks,
                        pcm: Pcm::from_samples(vec![]),
                    })),
                );
                s.sheet.sound.as_mut().unwrap().start = 2.5;
                s.sheet.sound.as_mut().unwrap().end = 9.;
            }
            if picking {
                s.sheet_act(Act::SoundGlyph);
            }
            let mut surface = Surface::new(w, h);
            s.draw(&mut surface);
            let path = dir.join(format!("sounds-{w}-{name}.ppm"));
            let mut out = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
            write!(out, "P6\n{w} {h}\n255\n").unwrap();
            for p in surface.pixels().as_chunks::<4>().0 {
                out.write_all(&p[..3]).unwrap()
            }
            out.flush().unwrap()
        }
    }
}

use stellarr_client::chat_ops::servers::{
    INVITE_INVALID, Listing, Request as Directory, View as Found,
};
fn listing(id: &str, name: &str, description: Option<&str>) -> Listing {
    Listing {
        id: id.into(),
        name: name.into(),
        description: description.map(Into::into),
        icon_url: None,
    }
}
/// The labels of the buttons the blocks show.
fn button_labels(s: &ChatScene) -> Vec<String> {
    let mut out = vec![];
    for b in s.blocks() {
        if let Block::Item { buttons, .. } | Block::Foot(_, buttons) | Block::Head(buttons) = b {
            out.extend(buttons.into_iter().map(|b| b.label));
        }
    }
    out
}
fn discovering(w: u32, h: u32) -> ChatScene {
    let mut s = scene(w, h, MEMBER, "me");
    s.open_server_discovery();
    assert!(s.sheet.open && s.sheet.scope == Scope::Discover);
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Servers(Directory::Discover)))
    ));
    s
}
fn found(s: &mut ChatScene) {
    let mut club = listing("p1", "Klub Planszówek", Some("Gramy w czwartki"));
    club.icon_url = Some("/assets/klub".into());
    s.chat_result(
        0,
        ResultView::Servers(Found::Public(vec![club, listing("p2", "Kino Nocne", None)])),
    );
}
/// A server picture for previews: a soft two-way gradient.
fn picture() -> Vec<u8> {
    (0..64 * 64)
        .flat_map(|i| [40 + (i % 64) as u8 * 3, 90 + (i / 64) as u8 * 2, 160, 255])
        .collect()
}

#[test]
fn discover_lists_and_searches_public_servers() {
    let mut s = discovering(1280, 800);
    assert!(shown(&s).contains(web!("shell.loadingServers")));
    assert_eq!(s.search_hint(), web!("shell.searchServersPlaceholder"));
    found(&mut s);
    let text = shown(&s);
    assert!(
        text.contains("Gramy w czwartki") && text.contains(web!("shell.publicServerNoDescription"))
    );
    // The search reads names and descriptions; an empty search is told
    // apart from an empty directory.
    typed(&mut s, Hit::Query, "czwartki");
    let text = shown(&s);
    assert!(text.contains("Klub Planszówek") && !text.contains("Kino Nocne"));
    typed(&mut s, Hit::Query, "zzz");
    assert!(shown(&s).contains(web!("shell.noServerMatch")));
    s.chat_result(0, ResultView::Error("x"));
    assert!(s.sheet.open, "an answer nobody waits for changes nothing");
    s.sheet_act(Act::RetryDirectory);
    assert!(matches!(
        next(&mut s),
        Some(Op::Servers(Directory::Discover))
    ));
    s.chat_result(0, ResultView::Error("Błąd sieci."));
    assert!(shown(&s).contains(web!("shell.serverDiscoveryFailed")));
    click(&mut s, Hit::Act(Act::RetryDirectory));
    assert!(matches!(
        next(&mut s),
        Some(Op::Servers(Directory::Discover))
    ));
    s.chat_result(0, ResultView::Servers(Found::Public(vec![])));
    s.sheet.query = Draft::default();
    assert!(shown(&s).contains(web!("shell.noPublicServers")));
    // Closing forgets everything; opening reads the list again.
    click(&mut s, Hit::Act(Act::CloseDialog));
    assert!(!s.sheet.open);
    s.open_server_discovery();
    assert!(s.sheet.listing.is_none() && s.sheet.query.body.is_empty());
}

#[test]
fn joining_from_the_directory_switches_to_the_server() {
    let mut s = discovering(1280, 800);
    found(&mut s);
    click(&mut s, Hit::Act(Act::JoinServer("p2".into())));
    assert!(matches!(
        next(&mut s),
        Some(Op::Servers(Directory::Join(id))) if id == "p2"
    ));
    assert!(button_labels(&s).contains(&web!("shell.joiningServer").to_owned()));
    // A join under way keeps the dialog and takes no second one.
    s.event(Event::Key(Key::Escape), 0);
    click(&mut s, Hit::Act(Act::JoinServer("p1".into())));
    assert!(s.sheet.open && next(&mut s).is_none());
    s.chat_result(0, ResultView::Error("Serwer odrzucił żądanie."));
    assert_eq!(s.sheet.error, web!("shell.serverJoinFailed"));
    click(&mut s, Hit::Act(Act::JoinServer("p2".into())));
    assert!(next(&mut s).is_some());
    s.import_destination(Some(1));
    s.chat_result(
        0,
        ResultView::Servers(Found::Joined(stellarr_client::Channel {
            id: "p2".into(),
            name: "Kino Nocne".into(),
        })),
    );
    assert!(!s.sheet.open);
    assert_eq!(s.take_action(), Some(Action::Server(1)));
}

#[test]
fn an_invite_link_joins_or_says_why_not() {
    let mut s = discovering(1280, 800);
    found(&mut s);
    // Nothing typed, nothing sent.
    click(&mut s, Hit::Act(Act::JoinInvite));
    assert!(next(&mut s).is_none());
    typed(
        &mut s,
        Hit::Field(LOOSE),
        " https://stellarr.test/invite/abc123 ",
    );
    s.event(Event::Key(Key::Enter), 0);
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Servers(Directory::Invite(link)))) if link == "https://stellarr.test/invite/abc123"
    ));
    assert!(button_labels(&s).contains(&web!("shell.joiningServer").to_owned()));
    s.chat_result(0, ResultView::Error(INVITE_INVALID));
    assert_eq!(s.sheet.error, web!("shell.inviteInvalidDetail"));
    assert!(s.sheet.open);
    click(&mut s, Hit::Act(Act::JoinInvite));
    assert!(next(&mut s).is_some());
    s.chat_result(0, ResultView::Error("Brak połączenia."));
    assert_eq!(s.sheet.error, web!("shell.serverJoinFailed"));
}

#[test]
#[ignore = "writes directory previews to STELLARR_PREVIEW_DIR"]
fn preview_discover() {
    use std::io::Write;
    let dir = std::path::PathBuf::from(std::env::var_os("STELLARR_PREVIEW_DIR").unwrap());
    for (w, h) in [(320, 680), (680, 760), (1280, 800)] {
        for name in ["loading", "list", "refused"] {
            let mut s = discovering(w, h);
            if name != "loading" {
                found(&mut s);
                s.image("/assets/klub".into(), 64, 64, picture());
            }
            if name == "refused" {
                typed(&mut s, Hit::Field(LOOSE), "abc123");
                s.sheet_act(Act::JoinInvite);
                assert!(next(&mut s).is_some());
                s.chat_result(0, ResultView::Error(INVITE_INVALID));
            }
            let mut surface = Surface::new(w, h);
            s.draw(&mut surface);
            let path = dir.join(format!("discover-{w}-{name}.ppm"));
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
#[ignore = "writes invite dialog previews to STELLARR_PREVIEW_DIR"]
fn preview_invite() {
    use std::io::Write;
    let dir = std::path::PathBuf::from(std::env::var_os("STELLARR_PREVIEW_DIR").unwrap());
    for (w, h) in [(320, 680), (680, 760), (1280, 800)] {
        for name in ["friends", "alone", "nolink"] {
            let mut s = if name == "alone" {
                scene(w, h, ADMIN, "me")
            } else {
                befriended(&["manageServer"])
            };
            s.resize(w, h);
            let answer = match name {
                "nolink" => ResultView::Moderated(Moderated::Invites(vec![])),
                "alone" => invites("http://localhost:8080/invite/abc", None),
                _ => invites(
                    "https://stellarr.test/invite/abc",
                    Some("2999-01-01T00:00:00Z"),
                ),
            };
            inviting(&mut s, answer);
            if name == "friends" {
                s.sheet_act(Act::SendInvite("ala".into()));
                assert!(next(&mut s).is_some());
                s.chat_result(0, ResultView::Done);
            }
            let mut surface = Surface::new(w, h);
            s.draw(&mut surface);
            let path = dir.join(format!("invite-{w}-{name}.ppm"));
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
fn discover_rows_show_a_servers_picture_once_it_loads() {
    let mut s = discovering(1280, 800);
    let mut garden = listing("p1", "Ogród", None);
    garden.icon_url = Some("/assets/garden".into());
    s.chat_result(
        0,
        ResultView::Servers(Found::Public(vec![
            garden,
            listing("p2", "Kino Nocne", None),
        ])),
    );
    let rows: Vec<Rect> = s
        .sheet_frame()
        .paint
        .iter()
        .filter_map(|p| match p {
            frame::Paint::Mark(r, panes::Mark::Server(..)) => Some(*r),
            _ => None,
        })
        .collect();
    assert_eq!(rows.len(), 2);
    let mut surface = Surface::new(1280, 800);
    // Beside the initials, inside the tile's rounded corners.
    let mut pixel = |s: &ChatScene, r: Rect| {
        s.draw(&mut surface);
        let at = ((r.y + 18) as usize * 1280 + (r.x + 4) as usize) * 4;
        surface.pixels()[at..at + 3].to_vec()
    };
    let initials = pixel(&s, rows[1]);
    assert_eq!(pixel(&s, rows[0]), initials, "initials until it loads");
    s.image(
        "/assets/garden".into(),
        64,
        64,
        [12, 34, 56, 255].repeat(64 * 64),
    );
    assert_eq!(pixel(&s, rows[0]), [12, 34, 56]);
    assert_eq!(pixel(&s, rows[1]), initials);
}

use stellarr_client::chat_ops::servers::NewServer;
fn creating(w: u32, h: u32) -> ChatScene {
    let mut s = scene(w, h, MEMBER, "me");
    s.open_server_create();
    assert_eq!(
        s.sheet_target().map(|t| (t.0, t.1)),
        Some((Scope::NewServer, Pane::Room))
    );
    assert!(s.take_action().is_none());
    s
}
fn created(s: &mut ChatScene) -> Option<NewServer> {
    match s.take_action() {
        Some(Action::Chat(0, Op::Servers(Directory::Create(new)))) => Some(*new),
        _ => None,
    }
}

#[test]
fn the_preview_rail_shows_the_other_servers_pictures() {
    let mut s = creating(1280, 800);
    s.servers(vec!["Studio".into(), "Klub".into()], 0);
    s.server_icon(1, Some("/assets/club".into()));
    let aside = s.sheet_frame().aside.unwrap();
    let mut surface = Surface::new(1280, 800);
    // The k-th tile of the preview's rail, beside its initials.
    let mut pixel = |s: &ChatScene, k: i32| {
        s.draw(&mut surface);
        let (x, y) = (aside.x + 40, aside.y + 87 + k * 48);
        let at = (y as usize * 1280 + x as usize) * 4;
        surface.pixels()[at..at + 3].to_vec()
    };
    let initials = pixel(&s, 0);
    assert_eq!(pixel(&s, 1), initials, "initials until it loads");
    s.image(
        "/assets/club".into(),
        64,
        64,
        [12, 34, 56, 255].repeat(64 * 64),
    );
    assert_eq!(pixel(&s, 1), [12, 34, 56]);
    assert_eq!(pixel(&s, 0), initials);
}

#[test]
fn a_server_is_named_given_channels_and_access_then_made() {
    let mut s = creating(1280, 800);
    assert_eq!(s.making_steps().1, "Krok 1 z 3");
    // Nothing goes forward without a name.
    assert!(!s.making_footer().ready);
    click(&mut s, Hit::Save);
    assert_eq!(s.sheet.making.step, 1);
    typed(&mut s, Hit::Field(making::NAME), "Klub");
    s.event(Event::Key(Key::Enter), 0);
    assert_eq!(s.sheet.making.step, 2);
    // The channels start from the web's suggestions; the two may not
    // share a name.
    typed(&mut s, Hit::Field(making::VOICE), "Ogólny");
    assert!(shown(&s).contains(web!("shell.starterChannelsClash")));
    // The refusal keeps the rows' inset, under the row it refuses.
    let f = s.sheet_frame();
    let alert = f.paint.iter().find_map(|p| match p {
        frame::Paint::Text(r, t, ..) if t == web!("shell.starterChannelsClash") => Some(*r),
        _ => None,
    });
    let row = f.paint.iter().find_map(|p| match p {
        frame::Paint::Copy(r, t, ..) if t == web!("shell.createServerVoiceChannelName") => Some(*r),
        _ => None,
    });
    let (alert, row) = (alert.unwrap(), row.unwrap());
    assert_eq!(alert.x, row.x);
    assert!(alert.y > row.y + row.height as i32);
    assert!(!s.making_footer().ready);
    click(&mut s, Hit::Save);
    assert_eq!(s.sheet.making.step, 2);
    typed(&mut s, Hit::Field(making::VOICE), "Pokój gier");
    assert!(shown(&s).contains("Powstanie pokój-gier") && shown(&s).contains("Powstanie #ogólny"));
    click(&mut s, Hit::Save);
    assert_eq!(s.making_steps().2, web!("shell.createServerStepAccess"));
    press(&mut s, |a| *a == Act::Access(true));
    press(&mut s, |a| *a == Act::Mentions(false));
    press(&mut s, |a| *a == Act::JoinSound);
    assert_eq!(s.making_footer().next, web!("shell.createServer"));
    click(&mut s, Hit::Save);
    assert_eq!(
        created(&mut s),
        Some(NewServer {
            name: "Klub".into(),
            description: String::new(),
            is_public: true,
            text_channel_name: Some("ogólny".into()),
            voice_channel_name: Some("pokój-gier".into()),
            mentions_only: false,
            voice_join_sound: false,
        })
    );
    // While it is made the dialog stays and takes nothing more.
    assert_eq!(s.making_footer().next, web!("shell.creatingServer"));
    s.event(Event::Key(Key::Escape), 0);
    click(&mut s, Hit::Reset);
    assert!(s.sheet.open && s.sheet.making.step == 3);
    s.import_destination(Some(1));
    s.chat_result(
        0,
        ResultView::Servers(Found::Joined(stellarr_client::Channel {
            id: "n1".into(),
            name: "Klub".into(),
        })),
    );
    // The app switches to it and brings the dialog back there.
    assert!(!s.sheet.open);
    assert_eq!(s.take_action(), Some(Action::Server(1)));
    assert_eq!(
        s.take_created_after_switch(),
        Some((1, "Klub".into(), String::new()))
    );
}

#[test]
fn create_now_checks_the_channels_and_a_refusal_returns_to_the_name() {
    let mut s = creating(1280, 800);
    typed(&mut s, Hit::Field(making::NAME), "Klub");
    typed(&mut s, Hit::Field(making::ABOUT), "Gramy w czwartki");
    click(&mut s, Hit::Save);
    typed(&mut s, Hit::Field(making::TEXT), "rozmowa");
    click(&mut s, Hit::Reset);
    assert_eq!(s.sheet.making.step, 1);
    // From the first step "create now" stops at the clash instead of a
    // refusal from the server.
    click(&mut s, Hit::Now);
    assert_eq!(s.sheet.making.step, 2);
    assert!(created(&mut s).is_none());
    press(&mut s, |a| *a == Act::StarterVoice);
    assert!(!shown(&s).contains(web!("shell.createServerVoiceChannelName")));
    click(&mut s, Hit::Now);
    let new = created(&mut s).expect("made at once");
    assert_eq!(new.description, "Gramy w czwartki");
    assert_eq!(new.voice_channel_name.as_deref(), Some(""));
    assert!(!new.is_public && new.mentions_only && new.voice_join_sound);
    assert_eq!(s.making_footer().now, Some(web!("shell.creatingServer")));
    s.chat_result(0, ResultView::Error("Serwer odrzucił żądanie."));
    assert_eq!(s.sheet.making.step, 1);
    assert!(shown(&s).contains(web!("shell.serverCreateFailed")));
    assert!(s.making_footer().ready);
}

#[test]
fn the_server_made_offers_its_link() {
    let mut s = scene(1280, 800, ADMIN, "me");
    s.open_created_server("Klub".into(), "Gramy".into());
    assert_eq!(s.making_steps().0, 3);
    assert_eq!(next(&mut s), Some(Op::Moderate(Task::CreateInvite)));
    assert!(shown(&s).contains(web!("auth.setup.inviteMaking")));
    assert!(shown(&s).contains("Serwer Klub jest gotowy."));
    s.sheet_act(Act::Copy(web!("auth.setup.inviteMaking").into()));
    assert!(s.take_action().is_none(), "nothing to copy yet");
    s.chat_result(
        0,
        ResultView::Moderated(Moderated::Created(from_json(
            r#"{"id":"i9","url":"https://stellarr.test/invite/klub","uses":0,"createdByName":"Ja","expiresAt":null}"#,
        ))),
    );
    assert!(shown(&s).contains(web!("auth.setup.inviteHint")));
    press(&mut s, |a| matches!(a, Act::Copy(_)));
    assert_eq!(
        s.take_action(),
        Some(Action::Copy("https://stellarr.test/invite/klub".into()))
    );
    assert!(button_labels(&s).contains(&web!("auth.setup.copied").to_owned()));
    click(&mut s, Hit::Save);
    assert!(!s.sheet.open);
    // A link that could not be made says so.
    s.open_created_server("Klub".into(), String::new());
    assert!(next(&mut s).is_some());
    s.chat_result(0, ResultView::Error("Brak uprawnień."));
    assert!(shown(&s).contains(web!("auth.setup.inviteFailed")));
}

#[test]
fn the_new_servers_link_waits_past_the_switchs_own_answers() {
    let mut s = scene(1280, 800, ADMIN, "me");
    s.open_created_server("Klub".into(), String::new());
    assert_eq!(next(&mut s), Some(Op::Moderate(Task::CreateInvite)));
    // The app asks for the new server's theme as it switches; that answer
    // is not the link's.
    s.chat_result(0, ResultView::Theme(None));
    assert!(matches!(s.sheet.making.link, making::Link::Making));
    assert!(shown(&s).contains(web!("auth.setup.inviteMaking")));
    s.chat_result(
        0,
        ResultView::Moderated(Moderated::Created(from_json(
            r#"{"id":"i9","url":"https://stellarr.test/invite/klub","uses":0,"createdByName":"Ja","expiresAt":null}"#,
        ))),
    );
    assert!(matches!(
        &s.sheet.making.link,
        making::Link::Ready(url) if url == "https://stellarr.test/invite/klub"
    ));
}

#[test]
fn the_discord_import_starts_from_the_first_step() {
    let mut s = creating(1280, 800);
    press(&mut s, |a| *a == Act::ImportDiscord);
    assert!(!s.sheet.open);
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Servers(Directory::Import(_))))
    ));
}

#[test]
#[ignore = "writes create dialog previews to STELLARR_PREVIEW_DIR"]
fn preview_create() {
    use std::io::Write;
    let dir = std::path::PathBuf::from(std::env::var_os("STELLARR_PREVIEW_DIR").unwrap());
    for (w, h) in [(320, 680), (680, 760), (1280, 800)] {
        for name in ["name", "refused", "channels", "access", "done"] {
            let mut s = if name == "done" {
                let mut s = scene(w, h, ADMIN, "me");
                s.open_created_server("Klub Planszówek".into(), String::new());
                assert!(next(&mut s).is_some());
                s.chat_result(
                    0,
                    ResultView::Moderated(Moderated::Created(from_json(
                        r#"{"id":"i9","url":"https://stellarr.test/invite/klub","uses":0,"createdByName":"Ja","expiresAt":null}"#,
                    ))),
                );
                s
            } else {
                creating(w, h)
            };
            if name != "done" {
                s.servers(vec!["Studio".into(), "Ogród".into()], 0);
                s.server_icon(1, Some("/assets/garden".into()));
                s.image("/assets/garden".into(), 64, 64, picture());
                s.sheet.loose[0] = Draft {
                    body: "Klub Planszówek".into(),
                    caret: 0,
                    anchor: None,
                };
            }
            if name == "refused" {
                s.sheet.making.refused = Some(web!("shell.serverCreateFailed"));
            }
            if name == "channels" {
                s.making_submit();
                s.sheet.loose[3] = Draft {
                    body: "ogólny".into(),
                    caret: 0,
                    anchor: None,
                };
            }
            if name == "access" {
                s.making_submit();
                s.making_submit();
                s.sheet_act(Act::Access(true));
            }
            let mut surface = Surface::new(w, h);
            s.draw(&mut surface);
            let path = dir.join(format!("create-{w}-{name}.ppm"));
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
fn invite_rows_copy_and_revoke_as_on_the_web() {
    let s = opened(1280, 800, ADMIN, "owner", Pane::Invites);
    let labels = button_labels(&s);
    assert!(labels.contains(&web!("srv.invites.copy").to_owned()));
    assert!(labels.contains(&web!("settings.revoke").to_owned()));
    assert!(!labels.contains(&web!("common.inviteFriends").to_owned()));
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
