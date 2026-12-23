use super::super::tests::{
    ADMIN, answer, choose, click, full, handed_to_kuba, hooks_listed, opened, press, shown, typed,
};
use super::*;
use crate::appearance::rows::{NOTE, px, snap};
use stellarr_client::from_json;

const HOOK_URL: &str = "https://stellarr.test/api/webhooks/h2/sekretny-token";
fn hook(id: &str, name: &str) -> Hook {
    from_json(&format!(
        r#"{{"id":"{id}","name":"{name}","channelId":"c1","createdAt":"2026-12-01T10:00:00Z","rotatedAt":null}}"#
    ))
}
fn hook_sent(s: &mut ChatScene) -> Option<webhooks::Action> {
    match s.take_action() {
        Some(Action::Chat(0, Op::Admin(Request::Webhooks(a)))) => Some(a),
        _ => None,
    }
}
/// The form of a new webhook is there, but cannot be used.
fn locked(s: &ChatScene) -> bool {
    let field = |b: &Block| matches!(b, Block::Row(_, _, Control::Locked(LOOSE)));
    s.blocks().iter().any(field) && s.sheet_frame().rect(&Hit::Field(LOOSE)).is_none()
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
    // At the limit the form stays, but nothing can be typed in it.
    assert!(locked(&s) && s.sheet.focus.is_none());
    press(&mut s, |a| *a == Act::CopyHook);
    assert_eq!(s.take_action(), Some(Action::Copy(HOOK_URL.into())));
    assert!(s.sheet.issued.as_ref().unwrap().copied);
    press(&mut s, |a| *a == Act::CloseIssued);
    assert!(s.sheet.issued.is_none());

    // Renamed in its row.
    press(&mut s, |a| *a == Act::RenameHook("h1".into()));
    assert_eq!(s.sheet.focus, Some(Hit::Field(LOOSE + 1)));
    // Bytes are what counts: 40 letters of two are too many, and it says so.
    s.event(Event::Key(Key::SelectAll), 0);
    s.event(Event::Text("ł".repeat(40)), 0);
    s.event(Event::Key(Key::Enter), 0);
    assert!(s.take_action().is_none());
    let why = name_bytes(web_form!("srv.webhooks.err.name"));
    assert!(shown(&s).contains(&why));
    let tree = crate::accessibility::Snapshot::new(1., None, Some(&s));
    let refused = tree.items.iter().find(|i| i.node.invalid().is_some());
    let about = refused.and_then(|i| i.node.description());
    assert!(about.is_some_and(|about| about.ends_with(&why)));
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
    answer(&mut s, true);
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
    answer(&mut s, true);
    assert!(s.sheet.issued.is_none());
    assert!(!shown(&s).contains("Testy"));
    assert!(matches!(hook_sent(&mut s), Some(webhooks::Action::Delete(h)) if h.id == "h1"));

    // A webhook deleted elsewhere: the API refuses, the sheet says so and
    // reads the list again.
    s.chat_result(
        0,
        ResultView::Error("Tego webhooka już nie ma. Lista została wczytana ponownie."),
    );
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
    choose(&mut s, HOOK_ROOM, |o| o.label == "#ogłoszenia");
    assert!(shown(&s).contains("#ogłoszenia"));
    typed(&mut s, Hit::Field(LOOSE), "Ogłoszenia");
    press(&mut s, |a| *a == Act::CreateHook);
    assert_eq!(
        hook_sent(&mut s),
        Some(webhooks::Action::Create("c3".into(), "Ogłoszenia".into()))
    );
    // Off on the instance: a note, and a form that cannot be used.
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
    assert!(locked(&s));
}

#[test]
fn a_button_that_cannot_be_used_is_passed_by() {
    let mut s = opened(1280, 800, ADMIN, "owner", Pane::Webhooks);
    let create = Hit::Act(Act::CreateHook);
    let after_room = |s: &mut ChatScene| {
        s.sheet.focus = Some(Hit::Act(Act::Pick(HOOK_ROOM)));
        s.event(Event::Tab { reverse: false }, 0);
        s.sheet.focus.clone()
    };
    // Without a name nothing can be created yet, and Tab begins again.
    click(&mut s, create.clone());
    assert_eq!(s.server_sheet_cursor(), Cursor::Default);
    assert_eq!(after_room(&mut s), Some(Hit::Close));
    typed(&mut s, Hit::Field(LOOSE), "Deploy");
    assert_eq!(after_room(&mut s), Some(create.clone()));
    let (r, _) = s.sheet_frame().rect(&create).unwrap();
    s.event(Event::Move(r.x + 9, r.y + 9), 0);
    assert_eq!(s.server_sheet_cursor(), Cursor::Pointer);
}

#[test]
fn a_webhooks_buttons_wrap_on_a_phone() {
    let s = opened(320, 640, ADMIN, "owner", Pane::Webhooks);
    let f = s.sheet_frame();
    let ways = [Act::RenameHook, Act::RotateHook, Act::DeleteHook];
    let [rename, rotate, delete] = ways.map(|a| f.rect(&Hit::Act(a("h1".into()))).unwrap().0);
    assert_eq!(
        (rotate.y, rotate.x),
        (rename.y, rename.x + rename.width as i32 + 16)
    );
    // The last has no room beside them.
    assert_eq!((delete.x, delete.y), (rename.x, rename.y + 32 + 16));
    // The way to make another begins under all of them.
    let field = f.rect(&Hit::Field(LOOSE)).unwrap().0;
    assert!(field.y > delete.y + 32);
}

/// Chrome's rows of the pane that cannot make a webhook: the note stands 4 px
/// over where a card would begin, on lines of 19.5 px, and a list is 320 px
/// wide where the field over it is wider.
#[test]
fn the_pane_begins_with_its_note_where_the_browser_has_it() {
    for (w, h, beside) in [(1280, 800, true), (420, 720, false)] {
        let mut s = opened(w, h, ADMIN, "owner", Pane::Webhooks);
        s.sheet.hooks.as_mut().unwrap().enabled = false;
        let f = s.sheet_frame();
        let top = f.shell.top();
        let note = web!("srv.webhooks.off");
        let (at, words) = (f.paint.iter())
            .find_map(|p| match p {
                Paint::Own(r, own) if own.said().detail == note => Some((*r, own.said())),
                _ => None,
            })
            .unwrap();
        assert_eq!(at.y, snap(top - px(4)), "{w}");
        let lines = NOTE.tall(&words.detail, at.width);
        let title = f.paint.iter().find_map(|p| match p {
            Paint::Heading(_, y, _) => Some(y.top(14, 1.)),
            _ => None,
        });
        let next = top + lines + px(10);
        let heading = super::super::frame::HEADING.at(next);
        assert_eq!(title, Some(heading.top(14, 1.)), "{w}");
        let field = f.paint.iter().find_map(|p| match p {
            Paint::Field(r, ..) => Some(r.width),
            _ => None,
        });
        let list = f.paint.iter().find_map(|p| match p {
            Paint::Choice(r, _) => Some(r.width),
            _ => None,
        });
        let wide = if beside { Some(320) } else { field };
        assert_eq!(list, wide, "{w}");
    }
}

/// Chrome's field of a new address is 44.8 px tall, and its note stands on
/// lines of 19.5.
#[test]
fn an_address_hands_on_what_its_pixels_leave_out() {
    let mut f = opened(1280, 800, ADMIN, "owner", Pane::Webhooks).sheet_frame();
    f.rest = 0;
    let address = Address {
        url: masked(HOOK_URL),
        note: "Tylko raz".into(),
    };
    let high = Box::new(address).place(&mut f, Rect::new(0, 0, 700, 0));
    // 16 px over the field and under it, and 10 under the note.
    assert_eq!(
        px(high as i32) + f.spare,
        px(16 + 24 + 16 + 10) + 51 + px(20 + 19) + 32
    );
}
