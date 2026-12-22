use super::super::making::{self, ABOUT, NAME, TEXT, VOICE};
use super::*;
use stellarr_client::chat_ops::servers::{NewServer, Request as Directory, View as Found};

fn creating(w: u32, h: u32) -> ChatScene {
    let mut s = scene(w, h, MEMBER, "me");
    s.open_server_create();
    assert!(s.sheet.open && s.sheet.scope == Scope::NewServer);
    assert!(s.take_action().is_none());
    s
}
/// The dialog on a step, reached by its own buttons.
fn on_step(w: u32, h: u32, step: u8) -> ChatScene {
    let mut s = creating(w, h);
    s.event(Event::Text("Klub".into()), 0);
    for _ in 1..step {
        click(&mut s, Hit::Save);
    }
    assert_eq!(s.sheet.making.step, step);
    s
}
fn created(s: &mut ChatScene) -> Option<NewServer> {
    match s.take_action() {
        Some(Action::Chat(0, Op::Servers(Directory::Create(new)))) => Some(*new),
        _ => None,
    }
}
fn link(url: &str) -> ResultView {
    ResultView::Moderated(Moderated::Created(from_json(&format!(
        r#"{{"id":"i9","url":"{url}","uses":0,"createdByName":"Ja","expiresAt":null}}"#
    ))))
}
fn off(s: &ChatScene, hit: &Hit) -> bool {
    card(s).find(hit).unwrap().off
}

#[test]
fn a_server_is_named_given_channels_and_access_then_made() {
    let mut s = creating(1280, 800);
    assert!(card(&s).says("Krok 1 z 3"));
    // The name is being typed at once, and nothing goes forward without it.
    assert_eq!(s.sheet.focus, Some(Hit::Field(NAME)));
    assert!(off(&s, &Hit::Save) && off(&s, &Hit::Now));
    s.event(Event::Key(Key::Enter), 0);
    assert_eq!(s.sheet.making.step, 1);
    s.event(Event::Text("Klub".into()), 0);
    s.event(Event::Key(Key::Enter), 0);
    assert_eq!(s.sheet.making.step, 2);
    // The channels start from the web's suggestions; the two may not
    // share a name.
    typed(&mut s, Hit::Field(VOICE), "Ogólny");
    let row = card(&s).find(&Hit::Field(VOICE)).unwrap().at;
    assert!(line(&s, web!("shell.starterChannelsClash")) > foot(row));
    assert!(off(&s, &Hit::Save));
    typed(&mut s, Hit::Field(VOICE), "Pokój gier");
    assert!(!card(&s).says(web!("shell.starterChannelsClash")));
    assert!(card(&s).says("Powstanie pokój-gier") && card(&s).says("Powstanie #ogólny"));
    click(&mut s, Hit::Save);
    // The last step begins on its chosen answer; the arrows change it.
    assert_eq!(s.sheet.focus, Some(Hit::Act(Act::Access(false))));
    s.event(Event::Key(Key::Down), 0);
    assert!(s.sheet.making.public);
    assert_eq!(s.sheet.focus, Some(Hit::Act(Act::Access(true))));
    click(&mut s, Hit::Act(Act::Mentions(false)));
    click(&mut s, Hit::Act(Act::JoinSound));
    assert!(card(&s).find(&Hit::Now).is_none());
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
    assert!(card(&s).says(web!("shell.creatingServer")));
    assert!(card(&s).stops.iter().all(|t| t.off));
    s.event(Event::Key(Key::Escape), 0);
    press(&mut s, 3, 3);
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
    let mut s = on_step(1280, 800, 1);
    click(&mut s, Hit::Field(ABOUT));
    s.event(Event::Text("Gramy".into()), 0);
    s.event(Event::Key(Key::Enter), 0);
    s.event(Event::Text("w czwartki".into()), 0);
    assert_eq!(s.sheet.making.step, 1, "Enter begins a line there");
    click(&mut s, Hit::Save);
    typed(&mut s, Hit::Field(TEXT), "rozmowa");
    click(&mut s, Hit::Reset);
    assert_eq!(s.sheet.making.step, 1);
    // From the first step "create now" stops at the clash instead of a
    // refusal from the server.
    click(&mut s, Hit::Now);
    assert_eq!(s.sheet.making.step, 2);
    assert!(created(&mut s).is_none());
    click(&mut s, Hit::Act(Act::StarterVoice));
    assert!(card(&s).find(&Hit::Field(VOICE)).is_none());
    click(&mut s, Hit::Now);
    let new = created(&mut s).expect("made at once");
    assert_eq!(new.description, "Gramy\nw czwartki");
    assert_eq!(new.voice_channel_name.as_deref(), Some(""));
    assert!(!new.is_public && new.mentions_only && new.voice_join_sound);
    // Only the button that began it says so.
    assert!(card(&s).says(web!("shell.creatingServer")));
    assert!(card(&s).says(web!("shell.createServerNext")));
    s.chat_result(0, ResultView::Error("Serwer odrzucił żądanie."));
    assert_eq!(s.sheet.making.step, 1);
    assert_eq!(s.sheet.focus, Some(Hit::Field(NAME)));
    assert!(card(&s).says(web!("shell.serverCreateFailed")));
    assert!(!off(&s, &Hit::Save));
    // Another name takes the refusal away.
    s.event(Event::Text(" 2".into()), 0);
    assert!(!card(&s).says(web!("shell.serverCreateFailed")));
    assert!(card(&s).says(web!("shell.serverNameDetail")));
}

#[test]
fn the_server_made_offers_its_link_and_says_it_is_copied() {
    let mut s = scene(1280, 800, ADMIN, "me");
    s.open_created_server("Klub".into(), "Gramy".into());
    assert_eq!(next(&mut s), Some(Op::Moderate(Task::CreateInvite)));
    assert!(card(&s).says("Serwer Klub jest gotowy."));
    let making = web!("auth.setup.inviteMaking");
    assert!(card(&s).says(making));
    assert!(off(&s, &Hit::Act(Act::Copy(making.into()))));
    let url = "https://stellarr.test/invite/klub";
    s.chat_result(0, link(url));
    let copy = Hit::Act(Act::Copy(url.into()));
    assert_eq!(line(&s, url), card(&s).find(&copy).unwrap().at.y);
    let button = |s: &ChatScene| {
        let mut found = deep(card(s).pieces).into_iter();
        found
            .find_map(|p| match p {
                Piece::Button(_, hit, deed) if hit == copy => Some((deed.icon, deed.label)),
                _ => None,
            })
            .unwrap()
    };
    assert_eq!(
        button(&s),
        (Some(("copy", 16)), web!("auth.setup.copy").to_owned())
    );
    click(&mut s, copy.clone());
    assert_eq!(s.take_action(), Some(Action::Copy(url.into())));
    assert_eq!(
        button(&s),
        (Some(("check", 16)), web!("auth.setup.copied").to_owned())
    );
    click(&mut s, Hit::Save);
    assert!(!s.sheet.open);
    // A link that could not be made says so.
    s.open_created_server("Klub".into(), String::new());
    assert!(next(&mut s).is_some());
    s.chat_result(0, ResultView::Error("Brak uprawnień."));
    let failed = web!("auth.setup.inviteFailed");
    let words = card(&s).words();
    assert!(words.iter().any(|(_, t)| failed.starts_with(t.as_str())));
    assert_eq!(card(&s).stops.len(), 2, "the cross and Done");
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
    let url = "https://stellarr.test/invite/klub";
    s.chat_result(0, link(url));
    assert!(card(&s).says(url));
}

#[test]
fn the_preview_shows_the_server_at_the_foot_of_the_rail() {
    let mut s = creating(1280, 800);
    let names = ["Studio", "Klub", "Ogród", "Kino", "Warsztat"];
    s.servers(names.map(String::from).to_vec(), 0);
    s.server_icon(4, Some("/assets/shop".into()));
    let tiles = |s: &ChatScene| -> Vec<(Rect, String)> {
        let all = deep(card(s).pieces).into_iter();
        all.filter_map(|p| match p {
            Piece::Server(r, name, ..) => Some((r, name)),
            _ => None,
        })
        .collect()
    };
    // The last four, and the new one under them.
    let shown = tiles(&s);
    let read: Vec<_> = shown.iter().map(|t| t.1.as_str()).collect();
    assert_eq!(read, ["Klub", "Ogród", "Kino", "Warsztat", ""]);
    assert!(shown.windows(2).all(|t| t[1].0.y - t[0].0.y == 48));
    assert!(card(&s).says(web!("auth.setup.emptyName")));
    let mut surface = Surface::new(1280, 800);
    // Beside the initials, inside the tile's rounded corners.
    let mut pixel = |s: &ChatScene, k: usize| {
        s.draw(&mut surface);
        let r = shown[k].0;
        let at = ((r.y + 20) as usize * 1280 + (r.x + 4) as usize) * 4;
        surface.pixels()[at..at + 3].to_vec()
    };
    let initials = pixel(&s, 0);
    assert_eq!(pixel(&s, 3), initials, "initials until it loads");
    s.image(
        "/assets/shop".into(),
        64,
        64,
        [12, 34, 56, 255].repeat(64 * 64),
    );
    assert_eq!(pixel(&s, 3), [12, 34, 56]);
    assert_eq!(pixel(&s, 0), initials);
    // It follows the form: the name, then the channels.
    s.event(Event::Text("Szachy".into()), 0);
    assert_eq!(tiles(&s)[4].1, "Szachy");
    click(&mut s, Hit::Save);
    let below = |s: &ChatScene, text: &str| {
        let words = card(s).words();
        words.iter().filter(|(_, t)| t == text).count()
    };
    typed(&mut s, Hit::Field(TEXT), "Turnieje");
    assert_eq!(below(&s, "turnieje"), 1);
    assert_eq!(below(&s, &web!("shell.voiceChannels").to_uppercase()), 1);
    click(&mut s, Hit::Act(Act::StarterVoice));
    assert_eq!(below(&s, &web!("shell.voiceChannels").to_uppercase()), 0);
    // Then the card a link opens, or the directory's once anyone may join.
    click(&mut s, Hit::Save);
    assert!(card(&s).says(web!("shell.createServerPreviewInvite")));
    click(&mut s, Hit::Act(Act::Access(true)));
    assert!(card(&s).says(web!("shell.createServerPreviewDiscover")));
}

/// In Chrome the preview begins 0.2 px under 148, and what is in it adds that
/// to parts of its own: the line under the name takes row 198.
#[test]
fn the_preview_stands_where_the_browser_has_it() {
    let s = creating(1280, 800);
    let caption = web!("shell.textChannels").to_uppercase();
    assert_eq!((line(&s, &caption), line(&s, "ogólny")), (213, 233));
    let rule = |p: &Piece<Hit>| matches!(p, Piece::Plate(r, 0, ..) if r.height == 1);
    let rules = deep(card(&s).pieces).into_iter().filter(rule);
    let rules: Vec<_> = rules
        .filter_map(|p| match p {
            Piece::Plate(r, ..) if r.x > 640 => Some(r.y),
            _ => None,
        })
        .collect();
    assert_eq!(rules, [198]);
}

#[test]
fn the_steps_fill_a_phone_and_scroll_in_a_low_window() {
    for (w, h) in [(1440, 900), (1000, 560), (768, 700), (767, 700), (390, 600)] {
        for step in 1..=3 {
            let mut s = on_step(w, h, step);
            let c = card(&s);
            let back = c.find(&Hit::Reset).unwrap().at;
            let save = c.find(&Hit::Save).unwrap().at;
            if w < 768 {
                assert_eq!(c.at, Rect::new(0, 0, w, h));
                // One over another, the way back nearest the thumb.
                assert_eq!((save.width, save.height), (w - 32, 44));
                assert_eq!(foot(back), h as i32 - 16);
                assert!(foot(save) < back.y);
            } else {
                let wide = 900.min(w - 48);
                assert_eq!((c.at.width, c.at.height), (wide, 620.min(h - 48)));
                assert_eq!((back.y, back.height), (save.y, 40));
                // The preview takes 380 px at the right.
                assert_eq!(end(save), end(c.at) - 1 - 380 - 32);
            }
            assert!(foot(c.view) <= save.y.min(back.y));
            // Everything on the step can be reached and seen.
            let mut seen = 0;
            while seen < c.stops.len() {
                s.event(Event::Tab { reverse: false }, 0);
                let c = card(&s);
                let stop = c.find(s.sheet.focus.as_ref().unwrap()).unwrap();
                if stop.scrolls {
                    let r = stop.at;
                    assert!(r.y >= c.view.y && foot(r) <= foot(c.view), "{w} {step}");
                }
                seen += 1;
            }
        }
    }
}

#[test]
fn tab_stops_once_at_each_choice() {
    let mut s = on_step(1280, 800, 3);
    let mut walked = vec![];
    for _ in 0..6 {
        walked.push(s.sheet.focus.clone().unwrap());
        s.event(Event::Tab { reverse: false }, 0);
    }
    assert_eq!(
        walked,
        [
            Hit::Act(Act::Access(false)),
            Hit::Act(Act::Mentions(true)),
            Hit::Act(Act::JoinSound),
            Hit::Reset,
            Hit::Save,
            Hit::Close,
        ]
    );
}

#[test]
fn the_arrows_go_by_lines_in_the_description() {
    let mut s = creating(1280, 800);
    click(&mut s, Hit::Field(ABOUT));
    s.event(Event::Text("raz\ndwa trzy".into()), 0);
    let caret = |s: &ChatScene| s.sheet.loose[1].caret;
    s.event(Event::Key(Key::Home), 0);
    assert_eq!(caret(&s), 4);
    s.event(Event::Key(Key::Up), 0);
    assert_eq!(caret(&s), 0);
    s.event(Event::Key(Key::End), 0);
    s.event(Event::Extend(Key::Down), 0);
    s.event(Event::Key(Key::Copy), 0);
    let Some(Action::Copy(text)) = s.take_action() else {
        panic!("nothing picked")
    };
    assert!(text.starts_with('\n') && "\ndwa trzy".starts_with(&text));
}

#[test]
fn the_steps_come_in_with_their_scrim_and_are_gone_at_once() {
    let mut s = creating(1280, 800);
    let mut surface = Surface::recorder(1280, 800);
    let mut least = |s: &ChatScene, now: u64| {
        surface.frame(now, Reduce::Off);
        surface.reset();
        s.draw_sheet_dialog(&mut surface);
        let layers = surface.layers().iter().map(|l| l.opacity);
        (surface.commands().is_empty(), layers.fold(1., f32::min))
    };
    least(&s, 0);
    let half = least(&s, 90).1;
    assert!(half > 0. && half < 1., "{half}");
    assert_eq!(least(&s, 400).1, 1.);
    // The next step fades in on the card that stands.
    s.event(Event::Text("Klub".into()), 0);
    s.event(Event::Key(Key::Enter), 0);
    least(&s, 500);
    let half = least(&s, 560).1;
    assert!(half > 0. && half < 1., "{half}");
    assert_eq!(least(&s, 800).1, 1.);
    s.event(Event::Key(Key::Escape), 0);
    assert!(least(&s, 816).0);
}
#[test]
fn a_reader_is_told_the_notes_and_not_the_picture() {
    let s = on_step(1280, 800, 1);
    let tree = crate::accessibility::Snapshot::new(1., None, Some(&s));
    let said: Vec<_> = tree.items.iter().filter_map(|i| i.node.value()).collect();
    for words in ["Krok 1 z 3", web!("shell.createServerPreviewTile")] {
        assert!(said.contains(&words), "no {words} in {said:?}");
    }
    // The picture beside the form, and what the name's field and the dialog
    // say themselves.
    for words in [
        web!("shell.createServerPreview"),
        web!("shell.textChannels"),
        web!("shell.serverName"),
        web!("auth.setup.serverDescription"),
    ] {
        assert!(!said.contains(&words), "{words} in {said:?}");
    }
    let about = |s: &ChatScene, name: &str| {
        let tree = crate::accessibility::Snapshot::new(1., None, Some(s));
        let mut all = tree.items.into_iter();
        let node = all.find(|i| i.node.label() == Some(name)).expect(name).node;
        (node.description().map(str::to_owned), node.invalid())
    };
    let note = web!("shell.serverNameDetail").to_owned();
    assert_eq!(about(&s, web!("shell.serverName")), (Some(note), None));
    // A refusal is said of its field and told at once.
    let mut s = on_step(1280, 800, 2);
    typed(&mut s, Hit::Field(VOICE), "Ogólny");
    let clash = web!("shell.starterChannelsClash");
    let voice = web!("shell.createServerVoiceChannelName");
    let refused = Some(accesskit::Invalid::True);
    assert_eq!(about(&s, voice), (Some(clash.to_owned()), refused));
    let tree = crate::accessibility::Snapshot::new(1., None, Some(&s));
    let mut alerts = tree.items.iter().filter(|i| i.node.live().is_some());
    assert!(alerts.any(|i| i.node.label() == Some(clash)));
}

#[test]
fn its_buttons_grow_for_a_finger() {
    let mut s = on_step(1280, 800, 1);
    grow_for_a_finger(&mut s, &[Hit::Act(Act::ImportDiscord), Hit::Now, Hit::Save]);
}
