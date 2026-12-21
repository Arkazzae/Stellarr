use super::super::tests::{ADMIN, full, press, scene, shown};
use super::*;

fn answer(s: &mut ChatScene, result: ResultView) {
    assert!(s.take_action().is_some(), "nothing was asked for");
    s.chat_result(0, result);
}

#[test]
fn a_list_that_did_not_come_can_be_asked_for_again() {
    for pane in [
        Pane::Invites,
        Pane::Bans,
        Pane::Audit,
        Pane::Emoji,
        Pane::Sounds,
    ] {
        let mut s = scene(1280, 800, ADMIN, "me");
        assert!(s.open_server_settings(pane));
        let mut read = full(ADMIN);
        (read.invites, read.bans, read.audit) = (None, None, None);
        (read.emoji, read.board) = (None, None);
        answer(&mut s, ResultView::Admin(Panel::Sheet(read)));
        assert!(shown(&s).contains(web!("common.loading")), "{pane:?}");
        answer(&mut s, ResultView::Error("Brak połączenia."));
        let why = s.sheet.failure().expect("a reason");
        assert!(shown(&s).contains(why), "{pane:?}");
        assert!(!shown(&s).contains(web!("common.loading")), "{pane:?}");
        assert!(s.sheet.error.is_empty(), "{pane:?} says it twice");
        press(&mut s, |a| *a == Act::Reread);
        assert!(s.sheet.failure().is_none(), "{pane:?} is being read");
        answer(&mut s, ResultView::Error("Brak połączenia."));
        assert_eq!(s.sheet.failure(), Some(why));
    }
}

#[test]
fn settings_that_did_not_load_can_be_asked_for_again() {
    let opens: [fn(&mut ChatScene) -> bool; 3] = [
        |s| s.open_server_settings(Pane::Overview),
        |s| s.open_channel_settings("c1"),
        |s| s.open_section_create(),
    ];
    for open in opens {
        let mut s = scene(1280, 800, ADMIN, "me");
        assert!(open(&mut s));
        answer(&mut s, ResultView::Error("Brak połączenia."));
        assert!(shown(&s).contains(web!("session.loadFailed")));
        press(&mut s, |a| *a == Act::Reread);
        answer(&mut s, ResultView::Admin(Panel::Sheet(full(ADMIN))));
        assert!(!shown(&s).contains(web!("session.loadFailed")));
        assert!(s.sheet.context.is_some());
    }
}
