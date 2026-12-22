use super::*;
use stellarr_ui::text::LineBox;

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
/// The one friend who can be invited: what the button says, and whether it
/// can be pressed.
fn sending(s: &ChatScene) -> (String, bool) {
    let c = card(s);
    let stop = c.find(&Hit::Act(Act::SendInvite("ala".into()))).unwrap();
    (stop.said.note.clone(), !stop.off)
}
fn copy(url: &str) -> Hit {
    Hit::Act(Act::Copy(url.into()))
}

#[test]
fn it_is_for_those_who_manage_the_server() {
    // Inviting alone is not enough, as on the web.
    let mut s = scene(1280, 800, MEMBER, "kuba");
    assert!(!s.open_invite());
    assert!(s.take_action().is_none() && !s.sheet.open);
    let mut s = befriended(&["manageServer"]);
    inviting(&mut s, invites("https://stellarr.test/invite/abc", None));
    assert_eq!(card(&s).title, "Zaproś znajomych na serwer Ognisko");
    // The right goes away while it is open: the dialog goes with it.
    s.composer_permissions(vec!["viewChannel".into(), "createInvite".into()]);
    assert!(!s.sheet.open);
}

#[test]
fn friends_get_the_servers_link_one_by_one() {
    let mut s = befriended(&["manageServer"]);
    let link = "https://stellarr.test/invite/abc";
    inviting(&mut s, invites(link, Some("2999-01-01T00:00:00Z")));
    assert_eq!(card(&s).detail, web!("invite.subtitle"));
    // Those not on the server first; a member is marked, not offered.
    let (ala, kuba) = (line(&s, "Ala"), line(&s, "Kuba"));
    assert!(ala < line(&s, web!("presence.idle")) && ala < kuba);
    assert!((line(&s, web!("invite.alreadyMember")) - kuba).abs() < 20);
    assert!(
        card(&s)
            .find(&Hit::Act(Act::SendInvite("kuba".into())))
            .is_none()
    );
    assert!(card(&s).says(web!("invite.linkLabel")) && card(&s).says(link));
    let words = card(&s).words();
    assert!(words.iter().any(|(_, t)| t.starts_with("Link wygasa za")));
    click(&mut s, Hit::Act(Act::SendInvite("ala".into())));
    assert_eq!(
        next(&mut s),
        Some(Op::Moderate(Task::SendInvite("i1".into(), "ala".into())))
    );
    assert_eq!(sending(&s), (web!("invite.sending").into(), false));
    s.sheet_act(Act::SendInvite("ala".into()));
    assert!(next(&mut s).is_none(), "one invitation at a time");
    s.chat_result(0, ResultView::Done);
    assert_eq!(sending(&s), (web!("invite.sent").into(), false));
    s.sheet_act(Act::SendInvite("ala".into()));
    assert!(next(&mut s).is_none(), "sent once");
    typed(&mut s, Hit::Query, "zzz");
    assert!(card(&s).says(web!("invite.noMatches")));
    // Closing forgets who was invited.
    s.close_server_settings();
    inviting(&mut s, invites(link, None));
    assert_eq!(sending(&s), (web!("invite.button").into(), true));
    let words = card(&s).words();
    let never = web!("invite.expiresNever");
    assert!(words.iter().any(|(_, t)| t.starts_with(never)));
}

#[test]
fn a_long_title_wraps_clear_of_the_cross() {
    let mut s = befriended(&["manageServer"]);
    s.resize(320, 680);
    let i = s.shell.server;
    s.shell.servers[i] = "Klub miłośników planszówek i długich wieczorów".into();
    inviting(&mut s, invites("https://stellarr.test/invite/abc", None));
    let c = card(&s);
    let cross = c.find(&Hit::Close).unwrap().at;
    let mut last = 0;
    for (face, whole) in [
        (Face::new(20, 700), c.title.clone()),
        (Face::regular(13), c.detail.clone()),
    ] {
        let lines = lines_in(&s, face);
        let lines: Vec<_> = lines.iter().filter(|l| whole.contains(&l.2)).collect();
        assert!(lines.len() > 1);
        let said: Vec<_> = lines.iter().map(|l| l.2.as_str()).collect();
        assert_eq!(said.join(" "), whole);
        for (x, y, text) in lines {
            assert!(x + face.width(text) as i32 <= cross.x);
            assert!(*y > last);
            last = *y;
        }
    }
    // The search and the list begin under it.
    assert!(c.find(&Hit::Query).unwrap().at.y > last);
}

/// Chrome's rows, the first of which begins at 244 19/64 px at 1280 x 800:
/// parts of a pixel add up from one to the next.
#[test]
fn friends_stand_in_rows_as_in_the_browser() {
    let s = befriended(&["manageServer"]);
    let mut p = Pen::new(0, 0, 400);
    p.y = 244. + 19. / 64.;
    s.friends(&mut p, false, &[(&s.social.list.friends[0].user, true); 6]);
    let tops = |size: u32| -> Vec<i32> {
        let drawn = p.pieces.iter().filter_map(|p| match p {
            Piece::Text(54, row, _, face, _) if face.size() == size => {
                Some(row.on(*face).top(size, 1.))
            }
            _ => None,
        });
        drawn.collect()
    };
    assert_eq!(tops(14), [252, 302, 352, 402, 451, 501]);
    assert_eq!(tops(12), [270, 320, 370, 420, 470, 519]);
}

#[test]
fn faces_carry_the_web_status_dot() {
    let mut s = scene(1280, 800, &["manageServer"], "me");
    s.social.list.friends = from_json(
        r#"[{"since":null,"user":{"id":"ada","username":"ada","displayName":"Ada","presence":"online"}},
            {"since":null,"user":{"id":"bea","username":"bea","displayName":"Bea","presence":"idle"}},
            {"since":null,"user":{"id":"cyr","username":"cyr","displayName":"Cyr","presence":"dnd"}},
            {"since":null,"user":{"id":"dan","username":"dan","displayName":"Dan","presence":"offline"}}]"#,
    );
    inviting(&mut s, invites("https://stellarr.test/invite/abc", None));
    let mut faces = vec![];
    for p in card(&s).pieces {
        if let Piece::Scroll(_, inner) = p {
            faces.extend(inner.into_iter().filter_map(|p| match p {
                Piece::Person(r, _, presence) => Some((r, presence)),
                _ => None,
            }))
        }
    }
    let presences: Vec<&str> = faces.iter().map(|(_, p)| p.as_str()).collect();
    assert_eq!(presences, ["online", "idle", "dnd", "offline"]);
    let mut surface = Surface::new(1280, 800);
    s.draw(&mut surface);
    let (t, ground) = (s.appearance.tones, s.appearance.colors[0]);
    // The middle of each dot: a disc, a bitten disc, a disc under its bar
    // and the hollow of a ring.
    for ((r, _), color) in
        faces
            .iter()
            .zip([t.presence_online, t.presence_idle, t.presence_dnd, ground])
    {
        let (x, y) = (r.x + 30, r.y + 30);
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
    // Said over the friends it is about.
    let failed = line(&s, web!("invite.sendFailed"));
    assert!(line(&s, web!("invite.searchPlaceholder")) < failed && failed < line(&s, "Ala"));
    assert_eq!(next(&mut s), Some(Op::Moderate(Task::Invites)));
    s.chat_result(0, ResultView::Moderated(Moderated::Invites(vec![])));
    // No link: nobody can be sent one, and a new one is offered.
    assert_eq!(sending(&s), (web!("invite.button").into(), false));
    s.sheet_act(Act::SendInvite("ala".into()));
    assert!(next(&mut s).is_none());
    let words = card(&s).words();
    assert!(
        words
            .iter()
            .any(|(_, t)| web!("invite.noLink").starts_with(t.as_str()))
    );
    click(&mut s, Hit::Act(Act::CreateInvite));
    assert_eq!(next(&mut s), Some(Op::Moderate(Task::CreateInvite)));
    s.chat_result(0, ResultView::Error("Brak uprawnień."));
    assert!(card(&s).says(web!("invite.createFailed")));
    click(&mut s, Hit::Act(Act::CreateInvite));
    assert_eq!(next(&mut s), Some(Op::Moderate(Task::CreateInvite)));
    s.chat_result(
        0,
        ResultView::Moderated(Moderated::Created(from_json(
            r#"{"id":"i2","url":"https://stellarr.test/invite/new","uses":0,"createdByName":"Ja","expiresAt":null}"#,
        ))),
    );
    assert!(card(&s).says("https://stellarr.test/invite/new"));
    assert!(!card(&s).says(web!("invite.createFailed")));
    assert_eq!(sending(&s), (web!("invite.button").into(), true));
}

#[test]
fn the_link_is_copied_and_a_local_one_gives_its_code() {
    let mut s = scene(1280, 800, ADMIN, "me");
    inviting(&mut s, invites("http://localhost:8080/invite/abc", None));
    // No friends: the dialog is the link alone, no taller than it.
    assert_eq!(card(&s).detail, web!("invite.subtitleAlone"));
    assert!(card(&s).find(&Hit::Query).is_none());
    assert!(card(&s).at.height < 400);
    assert!(card(&s).says(web!("auth.invite.codeLabel")));
    // How to let others in ends in the way to the guide.
    let words = card(&s).words();
    assert!(
        words
            .iter()
            .any(|(_, t)| t.starts_with(web!("invite.expiresNever")))
    );
    click(&mut s, Hit::Act(Act::OpenAccess));
    assert!(matches!(s.take_action(), Some(Action::OpenWeb(url)) if url.contains("inviting")));
    click(&mut s, copy("abc"));
    assert_eq!(s.take_action(), Some(Action::Copy("abc".into())));
    assert!(card(&s).says(web!("invite.copied")));
    // The next frame starts the label's wait and the window sleeps
    // until it ends, as the web's timer does.
    assert_eq!(s.invite_deadline(), Some(0));
    s.invite_tick(5_000);
    assert_eq!(s.invite_deadline(), Some(6_400));
    assert!(s.next_frame().is_some_and(|t| t <= 6_400));
    s.invite_tick(6_399);
    assert!(card(&s).says(web!("invite.copied")));
    s.invite_tick(6_400);
    assert!(card(&s).says(web!("invite.copy")));
    assert_eq!(s.invite_deadline(), None);
}

#[test]
fn the_way_to_the_guide_breaks_at_the_width_it_is_drawn_in() {
    let (plain, bold) = (Face::regular(12), Face::new(12, 500));
    for w in 360..460 {
        let mut s = scene(w, 720, ADMIN, "me");
        inviting(&mut s, invites("http://localhost:8080/invite/abc", None));
        // The hint is as wide as the field over it, 6 px past its button.
        let right = end(card(&s).find(&copy("abc")).unwrap().at) + 6;
        let links = lines_in(&s, bold);
        assert!(!links.is_empty());
        for (_, y, link) in links {
            let lead = lines_in(&s, plain).into_iter().find(|l| l.1 == y);
            let ahead = lead.map_or(0, |(.., text)| plain.run_advance(&text));
            let wide = ahead + bold.run_advance(&link);
            let room = right as u64 - 16;
            assert!((wide + 32) / 64 <= room, "{link} in a window of {w}");
        }
    }
}

#[test]
fn the_link_stays_on_the_foot_under_the_friends() {
    let link = "https://stellarr.test/invite/abc";
    for (w, h) in [(1440, 900), (1000, 500), (767, 700), (390, 844)] {
        let mut s = befriended(&["manageServer"]);
        s.resize(w, h);
        inviting(&mut s, invites(link, None));
        let c = card(&s);
        let copy = c.find(&copy(link)).unwrap().at;
        assert!(foot(c.view) < copy.y && foot(copy) < foot(c.at));
        if w < 768 {
            assert_eq!(c.at, Rect::new(0, 0, w, h));
        } else {
            assert_eq!((c.at.width, c.at.height), (480, 600.min(h - 64)));
        }
        // Everyone is offered with the name clear of the button.
        let send = c.find(&Hit::Act(Act::SendInvite("ala".into()))).unwrap().at;
        assert!(end(send) <= end(c.at) - 14);
        assert_eq!(send.height, if w < 768 { 44 } else { 32 });
    }
}

#[test]
fn its_rows_grow_with_their_buttons_for_a_finger() {
    let mut s = befriended(&["manageServer"]);
    let link = "https://stellarr.test/invite/abc";
    inviting(&mut s, invites(link, None));
    let send = Hit::Act(Act::SendInvite("ala".into()));
    grow_for_a_finger(&mut s, &[send.clone(), copy(link), Hit::Query]);
    // 8 px over and under it, also on a phone, whose rows are 58 px without.
    s.resize(390, 800);
    for touch in [true, false] {
        s.pointer_coarse(touch);
        let c = card(&s);
        let at = c.find(&send).unwrap().at;
        let held = |p: &Piece<Hit>| match p {
            Piece::Tile { at: row, .. } => row.y == at.y - 8 && foot(*row) == foot(at) + 8,
            _ => false,
        };
        assert!(at.height == 44 && deep(c.pieces).iter().any(held));
    }
}

/// The tops of Copy and of the note's lines under it, as in Chrome: the part
/// under the friends begins between two pixels.
#[test]
fn the_code_and_its_note_stand_where_the_browser_has_them() {
    let mut s = befriended(&["manageServer"]);
    s.resize(420, 720);
    let link = "http://localhost:8080/invite/stellarrdev2026a";
    inviting(&mut s, invites(link, Some("1970-01-08T00:00:00Z")));
    s.sheet.inviting.opened = Some(std::time::SystemTime::UNIX_EPOCH);
    let c = card(&s);
    assert_eq!(c.find(&copy("stellarrdev2026a")).unwrap().at.y, 583);
    let mut note: Vec<_> = c.words().into_iter().map(|(y, _)| y).collect();
    note.retain(|y| *y > 620);
    note.dedup();
    assert_eq!(note, [634, 651, 669, 686]);
}

/// Chrome begins the list at 244.297 px, and everything in it from there.
#[test]
fn the_list_begins_where_the_browser_has_it() {
    let mut s = befriended(&["manageServer"]);
    s.social.list.friends.retain(|f| f.user.id == "kuba");
    inviting(&mut s, invites("https://stellarr.test/invite/abc", None));
    let member = deep(card(&s).pieces).into_iter().find_map(|p| match p {
        Piece::Text(_, row, text, ..) if text == web!("invite.alreadyMember") => Some(row),
        _ => None,
    });
    // A line of 19.2 px in the middle of a row of 49.8 is at 259.6.
    let line = member.unwrap().on(Face::regular(12));
    let in_chrome = LineBox::below(12, 1920, 259, 60);
    assert_eq!(line.top(12, 1.), in_chrome.top(12, 1.));
}

/// Chrome's place of the code on a phone, whose field begins at 572.44 px,
/// and of the icon in the button beside it.
#[test]
fn a_code_and_its_copy_button_stand_as_in_the_browser() {
    let mut s = befriended(&["manageServer"]);
    s.resize(420, 720);
    inviting(&mut s, invites("http://localhost/invite/abc", None));
    let c = card(&s);
    let (r, entry) = c.entry(&super::super::invite::LINK).unwrap();
    assert_eq!((r.y, entry.caret_foot(r).1), (572, 609));
    let r = c.find(&copy("abc")).unwrap().at;
    let mut surface = Surface::new(420, 720);
    s.draw(&mut surface);
    let red = |x: i32, y: i32| surface.pixels()[(y * 420 + x) as usize * 4];
    let ground = red(r.x + 20, r.y + 16);
    let inked = |x: &i32| (r.y + 6..r.y + 26).any(|y| red(*x, y).abs_diff(ground) > 40);
    assert_eq!((r.x + 20..end(r)).find(inked), Some(r.x + 33));
}
