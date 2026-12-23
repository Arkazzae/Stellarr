use super::*;
use stellarr_client::chat_ops::servers::{
    INVITE_INVALID, Listing, Request as Directory, View as Found,
};
use stellarr_ui::text::LineBox;

fn listing(id: &str, name: &str, description: Option<&str>) -> Listing {
    Listing {
        id: id.into(),
        name: name.into(),
        description: description.map(Into::into),
        icon_url: None,
    }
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
    s.chat_result(
        0,
        ResultView::Servers(Found::Public(vec![
            listing("p1", "Klub Planszówek", Some("Gramy w czwartki")),
            listing("p2", "Kino Nocne", None),
        ])),
    );
}

#[test]
fn it_lists_and_searches_public_servers() {
    let mut s = discovering(1280, 800);
    // Until the list comes there is nothing to search.
    assert!(card(&s).find(&Hit::Query).unwrap().off);
    assert!(card(&s).says(web!("shell.searchServersPlaceholder")));
    found(&mut s);
    assert!(card(&s).says("Gramy w czwartki"));
    assert!(card(&s).says(web!("shell.publicServerNoDescription")));
    // The search reads names and descriptions; an empty search is told
    // apart from an empty directory.
    typed(&mut s, Hit::Query, "czwartki");
    assert!(card(&s).says("Klub Planszówek") && !card(&s).says("Kino Nocne"));
    typed(&mut s, Hit::Query, "zzz");
    assert!(card(&s).says(web!("shell.noServerMatch")));
    s.chat_result(0, ResultView::Error("x"));
    assert!(s.sheet.open, "an answer nobody waits for changes nothing");
    s.sheet_act(Act::RetryDirectory);
    assert!(matches!(
        next(&mut s),
        Some(Op::Servers(Directory::Discover))
    ));
    s.chat_result(0, ResultView::Error("Błąd sieci."));
    let line = web!("shell.serverDiscoveryFailed");
    assert!(
        card(&s)
            .words()
            .iter()
            .any(|(_, t)| line.starts_with(t.as_str()))
    );
    click(&mut s, Hit::Act(Act::RetryDirectory));
    assert!(matches!(
        next(&mut s),
        Some(Op::Servers(Directory::Discover))
    ));
    s.chat_result(0, ResultView::Servers(Found::Public(vec![])));
    typed(&mut s, Hit::Query, "");
    s.event(Event::Key(Key::Backspace), 0);
    assert!(card(&s).says(web!("shell.noPublicServers")));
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
    assert!(card(&s).says(web!("shell.joiningServer")));
    // A join under way keeps the dialog and takes no second one.
    s.event(Event::Key(Key::Escape), 0);
    click(&mut s, Hit::Act(Act::JoinServer("p1".into())));
    click(&mut s, Hit::Act(Act::CloseDialog));
    assert!(s.sheet.open && next(&mut s).is_none());
    s.chat_result(0, ResultView::Error("Serwer odrzucił żądanie."));
    // Why it failed stands between the list, which gives way, and Close.
    let (why, view) = (line(&s, web!("shell.serverJoinFailed")), card(&s).view);
    assert!(foot(view) < why && why < line(&s, web!("common.close")));
    click(&mut s, Hit::Act(Act::JoinServer("p2".into())));
    assert!(next(&mut s).is_some());
    // Asked from the messages side, which gives way to the server.
    s.social.open = true;
    s.import_destination(Some(1));
    s.chat_result(
        0,
        ResultView::Servers(Found::Joined(stellarr_client::Channel {
            id: "p2".into(),
            name: "Kino Nocne".into(),
        })),
    );
    assert!(!s.sheet.open && !s.social.open);
    assert_eq!(s.take_action(), Some(Action::Server(1)));
}

#[test]
fn an_invite_link_joins_or_says_why_not() {
    let mut s = discovering(1280, 800);
    found(&mut s);
    // Nothing typed, nothing to press.
    assert!(card(&s).find(&Hit::Act(Act::JoinInvite)).unwrap().off);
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
    assert!(card(&s).says(web!("shell.joiningServer")));
    s.chat_result(0, ResultView::Error(INVITE_INVALID));
    assert_eq!(s.sheet.error, web!("shell.inviteInvalidDetail"));
    assert!(s.sheet.open);
    click(&mut s, Hit::Act(Act::JoinInvite));
    assert!(next(&mut s).is_some());
    s.chat_result(0, ResultView::Error("Brak połączenia."));
    assert!(card(&s).says(web!("shell.serverJoinFailed")));
    // Another address takes the refusal of the last one away.
    typed(&mut s, Hit::Field(LOOSE), "xyz");
    assert!(!card(&s).says(web!("shell.serverJoinFailed")));
}

#[test]
fn rows_show_a_servers_picture_once_it_loads() {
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
    let mut rows = vec![];
    for p in card(&s).pieces {
        if let Piece::Scroll(_, inner) = p {
            rows.extend(inner.into_iter().filter_map(|p| match p {
                Piece::Server(r, ..) => Some(r),
                _ => None,
            }))
        }
    }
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

#[test]
fn it_is_a_card_with_its_head_centred_or_the_whole_phone() {
    for (w, h) in [(1440, 900), (1000, 600), (768, 700), (767, 700), (390, 844)] {
        let mut s = discovering(w, h);
        found(&mut s);
        let c = card(&s);
        if w < 768 {
            assert_eq!(c.at, Rect::new(0, 0, w, h));
        } else {
            assert_eq!((c.at.width, c.at.height), (560, 660.min(h - 64)));
        }
        let title = lines_in(&s, Face::new(if w < 768 { 20 } else { 24 }, 700));
        assert_eq!(title.len(), 1);
        let (x, _, text) = &title[0];
        let wide = Face::new(if w < 768 { 20 } else { 24 }, 700).width(text) as i32;
        let middle = c.at.x + c.at.width as i32 / 2;
        assert!((x + wide / 2 - middle).abs() <= 1, "{w}");
        // The list ends over Close, which stands on the foot.
        let close = c.find(&Hit::Act(Act::CloseDialog)).unwrap().at;
        assert!(foot(c.view) <= close.y && foot(close) < foot(c.at));
        // Rows reach past the column on both sides, inside the card.
        assert!(c.view.x > c.at.x && end(c.view) < end(c.at));
    }
}
#[test]
fn an_invite_link_to_this_server_opens_the_join_card() {
    let mut s = scene(1280, 800, MEMBER, "me");
    s.signed_in_to("https://czat.example");
    s.confirm_link("https://inny.example/invite/abc123".into());
    // Another server's stays a question before the browser.
    assert!(!s.sheet.open && s.tools.is_open());
    s.confirm_link("https://czat.example/invite/abc123".into());
    assert!(!s.tools.is_open());
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Servers(Directory::Discover)))
    ));
    // Nothing is joined until the person says so.
    assert!(line(&s, "https://czat.example/invite/abc123") > 0);
    s.event(Event::Key(Key::Enter), 0);
    let sent = s.take_action();
    let Some(Action::Chat(0, Op::Servers(Directory::Invite(link)))) = sent else {
        panic!()
    };
    assert_eq!(link, "https://czat.example/invite/abc123");
}
#[test]
fn an_invite_link_to_another_address_asks_it_before_the_browser() {
    let mut s = scene(1280, 800, MEMBER, "me");
    s.signed_in_to("https://czat.example");
    let url = "https://inny.example/invite/abc123";
    s.follow_link(url.into(), "wpadnij");
    let Some(Action::Invite(invite)) = s.take_action() else {
        panic!()
    };
    let named = (invite.origin.as_str(), invite.code.as_str());
    assert_eq!(named, ("https://inny.example", "abc123"));
    assert!(!s.sheet.open && !s.tools.is_open());
    // Words that name another address are asked about before this one is.
    s.follow_link(url.into(), "https://czat.example");
    assert!(s.take_action().is_none() && s.tools.is_open());
}

#[test]
fn its_rows_grow_with_their_buttons_for_a_finger() {
    let mut s = discovering(1280, 800);
    found(&mut s);
    let join = |id: &str| Hit::Act(Act::JoinServer(id.into()));
    let all = [
        join("p1"),
        join("p2"),
        Hit::Act(Act::JoinInvite),
        Hit::Query,
    ];
    grow_for_a_finger(&mut s, &all);
    let c = card(&s);
    let [one, two, code, _] = all.map(|hit| c.find(&hit).unwrap().at);
    assert!(two.y - foot(one) >= 16);
    let around = |p: Piece<Hit>| match p {
        Piece::Well(r, _, Well::Joined, _) => r.y == code.y - 7 && foot(r) == foot(code) + 7,
        _ => false,
    };
    assert!(deep(c.pieces).into_iter().any(around));
}

/// Chrome's lines of the invitation's code: the box of 46 px round it begins
/// between two pixels, and its words round from there.
#[test]
fn an_invitations_code_stands_where_the_browser_has_it() {
    for ((w, h), size, line, (top, below)) in [
        ((1280, 800), 13, 2080, (210, 48)),
        ((420, 720), 16, 2560, (120, 64)),
    ] {
        let s = discovering(w, h);
        let c = card(&s);
        let (r, entry) = c.entry(&Hit::Field(LOOSE)).unwrap();
        let in_chrome = LineBox::below(size, line, top, below).top(size, 1.);
        let foot = in_chrome + (1.26 * size as f32).round() as i32;
        assert_eq!(entry.caret_foot(r).1, foot, "{w}");
    }
}

/// Chrome's lines in the dashed box, which begins between two pixels.
#[test]
fn an_empty_directory_says_so_where_the_browser_does() {
    let mut s = discovering(420, 720);
    s.chat_result(0, ResultView::Servers(Found::Public(vec![])));
    let top = |text: &str| {
        let line = deep(card(&s).pieces).into_iter().find_map(|p| match p {
            Piece::Text(_, row, t, face, _) if text.starts_with(&t) => {
                Some(row.on(face).top(face.size(), 1.))
            }
            _ => None,
        });
        line.unwrap()
    };
    let (title, detail) = (
        web!("shell.noPublicServers"),
        web!("shell.noPublicServersDetail"),
    );
    assert_eq!((top(title), top(detail)), (356, 385));
}
