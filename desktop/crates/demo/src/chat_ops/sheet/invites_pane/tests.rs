use super::super::tests::{ADMIN, opened, press, shown};
use super::*;
use stellarr_client::from_json;

#[test]
fn links_are_short_and_say_what_is_left_of_them() {
    let full = |url: &str, max: &str| -> Invite {
        from_json(&format!(
            r#"{{"id":"i","url":"{url}","uses":2,"maxUses":{max},"createdByName":"Ola","expiresAt":null}}"#
        ))
    };
    assert_eq!(
        short("https://stellarr.test/invite/abc"),
        (None, "invite/abc".into())
    );
    let (code, shown) = short("http://localhost:3000/invite/abc");
    assert_eq!((code.as_deref(), shown.as_str()), (Some("abc"), "abc"));
    assert!(uses(&full("x", "25")).contains("25"));
    assert!(!uses(&full("x", "null")).contains("null"));
    assert_eq!(expiry(Expiry::Never), web!("settings.expiresNever"));
    assert!(expiry(Expiry::Days(6)).contains('6'));
}

#[test]
fn a_link_is_copied_made_and_revoked_without_a_question() {
    let mut s = opened(1280, 800, ADMIN, "me", Pane::Invites);
    press(&mut s, |a| matches!(a, Act::Copy(_)));
    assert_eq!(
        s.take_action(),
        Some(Action::Copy("https://stellarr.test/invite/abc".into()))
    );
    assert!(shown(&s).contains(web!("invite.copied")));
    press(&mut s, |a| matches!(a, Act::Revoke(_)));
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Moderate(Task::Revoke(id)))) if id == "i1"
    ));
    assert!(shown(&s).contains(web!("srv.invites.empty")));
    // Nothing else is sent before the answer, and a refusal says so and
    // reads the links again.
    press(&mut s, |a| *a == Act::CreateInvite);
    assert!(s.take_action().is_none());
    s.chat_result(0, ResultView::Error("Brak uprawnień."));
    assert!(shown(&s).contains(web!("settings.inviteActionFailed")));
    s.flush_sheet();
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Admin(Request::Sheet)))
    ));
    press(&mut s, |a| *a == Act::CreateInvite);
    assert!(s.sheet.waiting(Wait::Write));
}
