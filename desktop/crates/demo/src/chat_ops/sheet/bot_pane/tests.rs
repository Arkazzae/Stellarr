use super::super::tests::{
    ADMIN, answer, bot_sent, catalogue, click, full, handed_to_kuba, opened, press, shown,
};
use super::*;
use stellarr_client::chat_ops::admin::bots;

#[test]
fn a_bot_view_closes_when_the_bot_or_the_ownership_goes() {
    let mut s = opened(1280, 800, ADMIN, "owner", Pane::Bots);
    // Pogoda leaves the catalogue while its review is open: the refusal
    // reads the list again and the review closes.
    press(&mut s, |a| *a == Act::BotOpen("pogoda".into()));
    press(&mut s, |a| *a == Act::BotRoom(Use::Answer, "c1".into()));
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
    assert!(s.take_action().is_none());
    // Whoever wrote it has a page.
    press(&mut s, |a| matches!(a, Act::Visit(_)));
    assert_eq!(
        s.take_action(),
        Some(Action::OpenWeb("https://ola.test".into()))
    );
    press(&mut s, |a| *a == Act::BotRoom(Use::Answer, "c1".into()));
    press(&mut s, |a| *a == Act::BotInstall);
    assert!(matches!(
        bot_sent(&mut s),
        Some(bots::Action::Apply { app, change: bots::ChangeSet::Install(chosen), .. })
            if app == "kostka" && chosen == [(Use::Answer, vec!["c1".to_owned()])]
    ));
    s.chat_result(0, catalogue(true, true));
    assert!(s.sheet.bots.open.is_none());
    assert!(shown(&s).contains("zainstalowany"));

    // What waits on an installed bot: the operator and the revision.
    press(&mut s, |a| *a == Act::BotOpen("pogoda".into()));
    assert_eq!(s.sheet.bots.rooms, [(Use::Answer, "c1".into())]);
    assert!(!shown(&s).contains(web!("srv.bots.messageChannels")));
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
    press(&mut s, |a| *a == Act::BotRoom(Use::Answer, "c1".into()));
    assert!(shown(&s).contains(web!("srv.bots.manage.channelsEmpty")));
    press(&mut s, |a| *a == Act::BotChannels(Use::Answer));
    assert!(matches!(
        bot_sent(&mut s),
        Some(bots::Action::Apply { change: bots::ChangeSet::Channels(Use::Answer, rooms), .. }) if rooms.is_empty()
    ));
    s.chat_result(0, catalogue(true, true));

    // Uninstalling asks first.
    press(&mut s, |a| *a == Act::BotUninstall);
    assert!(s.take_action().is_none());
    answer(&mut s, true);
    assert!(matches!(
        bot_sent(&mut s),
        Some(bots::Action::Apply {
            change: bots::ChangeSet::Remove,
            ..
        })
    ));
    s.chat_result(0, catalogue(true, false));
    assert!(s.sheet.bots.open.is_none() && shown(&s).contains("odinstalowany"));

    // Its own button leaves a bot's view, Escape all of the settings.
    press(&mut s, |a| *a == Act::BotOpen("kostka".into()));
    press(&mut s, |a| *a == Act::BotBack);
    assert!(s.sheet.open && s.sheet.bots.open.is_none());
    press(&mut s, |a| *a == Act::BotOpen("kostka".into()));
    s.event(Event::Key(Key::Escape), 0);
    assert!(!s.sheet.open);
}

/// A bot that only posts has no commands to review, and its channels are
/// chosen and saved as ones for messages.
#[test]
fn a_bot_that_posts_on_its_own_says_so_and_has_channels_for_that() {
    let listed = |installed: bool| {
        let ResultView::Admin(Panel::Bots(list)) = catalogue(false, true) else {
            unreachable!()
        };
        let mut list = Arc::into_inner(list).unwrap();
        let [kostka, pogoda] = &mut list.bots[..] else {
            unreachable!()
        };
        kostka.app.permissions = vec!["messages.send".into()];
        kostka.app.commands.clear();
        if installed {
            let mut held = pogoda.installation.clone().unwrap();
            held.pending = None;
            held.operator = kostka.app.operator.clone();
            held.permissions = kostka.app.permissions.clone();
            held.message_channel_ids = std::mem::take(&mut held.channel_ids);
            kostka.installation = Some(held);
        }
        ResultView::Admin(Panel::Bots(Arc::new(list)))
    };
    let mut s = opened(1280, 800, ADMIN, "owner", Pane::Overview);
    click(&mut s, Hit::Nav(Pane::Bots));
    assert_eq!(bot_sent(&mut s), Some(bots::Action::List));
    s.chat_result(0, listed(false));
    press(&mut s, |a| *a == Act::BotOpen("kostka".into()));
    let text = shown(&s);
    assert!(text.contains(web!("srv.bots.review.posts")));
    assert!(text.contains(web!("srv.bots.messageChannels")));
    assert!(!text.contains(web!("srv.bots.channels")));
    assert!(!text.contains(web!("srv.bots.review.sendsTitle")));
    press(&mut s, |a| *a == Act::BotInstall);
    assert!(s.take_action().is_none(), "no channel is chosen yet");
    press(&mut s, |a| *a == Act::BotRoom(Use::Post, "c1".into()));
    press(&mut s, |a| *a == Act::BotInstall);
    assert!(matches!(
        bot_sent(&mut s),
        Some(bots::Action::Apply { change: bots::ChangeSet::Install(chosen), .. })
            if chosen == [(Use::Post, vec!["c1".to_owned()])]
    ));
    s.chat_result(0, listed(true));

    press(&mut s, |a| *a == Act::BotOpen("kostka".into()));
    assert_eq!(s.sheet.bots.rooms, [(Use::Post, "c1".into())]);
    press(&mut s, |a| *a == Act::BotRoom(Use::Post, "c1".into()));
    assert!(shown(&s).contains(web!("srv.bots.manage.messageChannelsEmpty")));
    press(&mut s, |a| *a == Act::BotChannels(Use::Post));
    assert!(matches!(
        bot_sent(&mut s),
        Some(bots::Action::Apply { change: bots::ChangeSet::Channels(Use::Post, rooms), .. })
            if rooms.is_empty()
    ));
}

/// The marks that isolate a run draw its line in a system font, so only a
/// name that could turn its surroundings around gets them.
#[test]
fn only_a_name_that_changes_direction_is_isolated() {
    assert_eq!(isolate("Klub Kości"), "Klub Kości");
    assert_eq!(isolate("שלום"), "\u{2068}שלום\u{2069}");
    assert_eq!(isolate("a\u{202e}b"), "\u{2068}a\u{202e}b\u{2069}");
}

/// With a list for each, the first is out of sight at the button, so what was
/// ticked in both is said there; a reader hears which list a box is in.
#[test]
fn a_bot_that_does_both_says_how_many_channels_it_gets_for_each() {
    let ResultView::Admin(Panel::Bots(list)) = catalogue(false, true) else {
        unreachable!()
    };
    let mut list = Arc::into_inner(list).unwrap();
    list.bots[0].app.permissions = vec!["commands.respond".into(), "messages.send".into()];
    let mut s = opened(420, 720, ADMIN, "owner", Pane::Bots);
    s.refresh_bots();
    assert_eq!(bot_sent(&mut s), Some(bots::Action::List));
    s.chat_result(0, ResultView::Admin(Panel::Bots(Arc::new(list))));
    press(&mut s, |a| *a == Act::BotOpen("kostka".into()));
    let note = |s: &ChatScene| {
        let foot = |b| match b {
            Block::Foot(note, _) => Some(note),
            _ => None,
        };
        s.blocks().into_iter().find_map(foot).unwrap()
    };
    assert_eq!(note(&s), web!("srv.bots.review.needsChannel"));
    press(&mut s, |a| *a == Act::BotRoom(Use::Post, "c1".into()));
    let said = language::filled(
        web_form!("srv.bots.review.chosen"),
        &[("commands", "0"), ("messages", "1")],
    );
    assert_eq!(note(&s), said);

    let f = s.sheet_frame();
    let rect = |act: Act| f.rect(&Hit::Act(act)).unwrap().0;
    let (back, install) = (rect(Act::BotBack), rect(Act::BotInstall));
    assert_eq!(back.y, install.y, "both buttons go under the note");
    let lists: Vec<_> = (f.paint.iter())
        .filter_map(|p| match p {
            Paint::Own(_, own) if own.said().ticked.is_some() => Some(own.said().detail),
            _ => None,
        })
        .collect();
    assert!(lists.contains(&web!("srv.bots.channels").to_owned()));
    assert!(lists.contains(&web!("srv.bots.messageChannels").to_owned()));
}

#[test]
fn a_permission_that_came_or_went_is_worded() {
    let said = |what: &str, permission: Option<&str>| {
        difference(&Difference {
            what: what.into(),
            command: None,
            option: None,
            permission: permission.map(Into::into),
        })
    };
    let (added, removed) = ("permission.added", "permission.removed");
    for (what, permission, words) in [
        (
            added,
            Some("commands.respond"),
            web!("srv.bots.change.mayAnswer"),
        ),
        (
            added,
            Some("messages.send"),
            web!("srv.bots.change.mayPost"),
        ),
        (
            removed,
            Some("commands.respond"),
            web!("srv.bots.change.mayNotAnswer"),
        ),
        (
            removed,
            Some("messages.send"),
            web!("srv.bots.change.mayNotPost"),
        ),
        (
            added,
            Some("voice.join"),
            web!("srv.bots.change.permissionAdded"),
        ),
        (added, None, web!("srv.bots.change.permissionAdded")),
        (removed, None, web!("srv.bots.change.permissionRemoved")),
    ] {
        assert_eq!(said(what, permission), words);
    }
}

#[test]
fn a_channel_that_waits_greys_its_box_and_not_its_name() {
    let s = opened(1280, 800, ADMIN, "owner", Pane::Bots);
    let [waits, free] = [true, false].map(|off| {
        let mut paper = Surface::new(300, 50);
        let row = Tick {
            what: Use::Answer,
            id: "c1".into(),
            name: "#general".into(),
            on: true,
            off,
            rest: 0,
        };
        row.draw(&s, &mut paper, Rect::new(0, 0, 300, 50), State::default());
        paper.pixels().to_vec()
    });
    assert_ne!(waits, free);
    let names = |p: &[u8]| -> Vec<u8> {
        let rows = p.chunks(4 * 300);
        rows.flat_map(|row| row[4 * 20..].iter().copied()).collect()
    };
    assert_eq!(names(&waits), names(&free));
}

/// `label.sec-row` with a check box: 50.4 px and the rule over it, and no
/// hand over any of it.
#[test]
fn a_channel_to_tick_is_a_label_as_in_the_browser() {
    let mut s = opened(1280, 800, ADMIN, "owner", Pane::Bots);
    let rooms = ["a", "b", "c", "d", "e", "f"];
    let ResultView::Admin(Panel::Bots(list)) = catalogue(false, false) else {
        unreachable!()
    };
    let mut list = Arc::into_inner(list).unwrap();
    list.channels = rooms.map(|id| (id.into(), id.into())).into();
    s.sheet.bots.list = Some(Arc::new(list));
    press(&mut s, |a| *a == Act::BotOpen("kostka".into()));
    let tops: Vec<_> = rooms
        .iter()
        .map(|id| {
            s.sheet_frame()
                .rect(&Hit::Act(Act::BotRoom(Use::Answer, (*id).into())))
        })
        .map(|at| at.unwrap().0.y)
        .collect();
    assert!((256..=257).contains(&(tops[5] - tops[0])), "{tops:?}");
    press(&mut s, |a| *a == Act::BotRoom(Use::Answer, "c".into()));
    assert_eq!(s.sheet.bots.rooms, [(Use::Answer, "c".into())]);
    assert_eq!(s.server_sheet_cursor(), Cursor::Default);
}
