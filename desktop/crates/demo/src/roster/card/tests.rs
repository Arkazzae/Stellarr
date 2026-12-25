use super::*;
use crate::language::{Locale, sign_in};
use crate::select::tests::{clicks, copied, drag, place as spot};
use std::io::Write;
use stellarr_client::social::{Request, User, View};

fn fixture(w: u32, h: u32, relation: &str) -> ChatScene {
    let mut scene = ChatScene::connected(
        w,
        h,
        "Klub Nocny".into(),
        "Ada Nowak".into(),
        ["ogólny", "nocne-wypady", "fotografia", "giełda-sprzętu"]
            .map(String::from)
            .to_vec(),
    );
    let mut members = [
        "Ada Nowak",
        "Emil Polak",
        "Mira Lis",
        "Norbert Rak",
        "Stefan Król",
        "Zofia Kot",
    ]
    .into_iter()
    .enumerate()
    .map(|(i, name)| Member {
        id: format!("00000000-0000-4000-8000-{:012}", i + 1),
        username: ["ada", "emil", "mira", "norbert", "stefan", "zofia"][i].into(),
        display_name: name.into(),
        presence: ["online", "idle", "dnd", "online", "offline", "offline"][i].into(),
        ..Default::default()
    })
    .collect::<Vec<_>>();
    let m = &mut members[1];
    m.custom_status = Some("W górach".into());
    m.bio = Some("Lubię fotografię i nocne spacery.".into());
    if relation == "emoji" {
        m.custom_status = Some("W górach :sun:".into());
        m.bio = Some("**Fotografia** i *spacery* :sun: [Album](https://example.org)".into());
    }
    m.pronouns = Some("on/jego".into());
    let user = User {
        id: m.id.clone(),
        ..Default::default()
    };
    match relation {
        "blocked" => scene.social.list.blocked.push(user),
        "incoming" | "outgoing" => scene.social.list.requests.push(Request {
            id: "i".into(),
            direction: relation.into(),
            user,
            sent_at: None,
        }),
        _ => {}
    }
    scene.me_id(members[0].id.clone());
    scene.roster_members(&members);
    let rows: Vec<_> = [
        "Kto idzie dziś na nocny spacer?",
        "Ja! Spotkajmy się o 20:30.",
        "Do zobaczenia przy bramie!",
    ]
    .into_iter()
    .enumerate()
    .map(|(i, text)| {
        let mut m = stellarr_client::Message {
            id: format!("m{i}"),
            channel_id: "a".into(),
            content: text.into(),
            created_at: format!("2026-12-19 18:4{i}"),
            ..Default::default()
        };
        if relation == "emoji" {
            m.content = [
                "Spacer :sun: dziś? :unknown:",
                "Tak! :sun: :sun:",
                "Kod `:sun:` i ||:sun:||",
            ][i]
                .into();
            if i == 0 {
                m.reactions.push(stellarr_client::Reaction {
                    emoji: ":sun:".into(),
                    count: 2,
                    mine: false,
                });
            }
        }
        m.author.id = members[i].id.clone();
        m.author.display_name = members[i].display_name.clone();
        std::sync::Arc::new(m)
    })
    .collect();
    scene.snapshot(
        0,
        rows.iter().enumerate().map(|(i, m)| Message {
            raw: Some(m),
            id: &m.id,
            name: &m.author.display_name,
            author_id: &m.author.id,
            own: i == 0,
            edited: false,
            likes: 0,
            liked: false,
            reply: None,
            content: &m.content,
            created_at: &m.created_at,
        }),
        false,
    );
    let x = scene.geometry.viewport.x + scene.geometry.padding() + 60;
    let y = scene.row_y(1) + scene.room().messages[1].face_top(scene.appearance.style) as i32 + 8;
    scene.pointer = Some((x, y));
    assert!(scene.author_card(1));
    assert!(matches!(
        scene.take_action(),
        Some(Action::Social(Op::Profile(..)))
    ));
    scene.social_result(View::Profile(
        members[1].id.clone(),
        None,
        Some(Membership {
            role: "Fotograf".into(),
            color: "#93abbc".into(),
            joined_at: "2026-03-19".into(),
        }),
    ));
    scene
}

#[test]
fn profile_actions_and_bounds() {
    for (w, h) in [(320, 220), (320, 700), (680, 680), (1280, 800)] {
        for relation in ["incoming", "blocked", "invite", "outgoing"] {
            let mut scene = fixture(w, h, relation);
            if h == 220 {
                // So low a room has no space for the message it opened from.
                let at = Rect::new(60, 60, 40, 40);
                scene.shell.card.as_mut().unwrap().anchor = Anchor::Fixed(at);
            }
            let l = scene.card_layout().unwrap();
            let window = Rect::new(0, 0, w, h);
            assert_eq!(l.rect.intersection(window), Some(l.rect));
            assert_eq!(l.input().is_none(), relation == "blocked");
            // A low window scrolls the card, field and all.
            assert_eq!(l.limit > 0, h == 220, "{w}x{h}");
            let whole = Rect::new(l.rect.x, l.rect.y, l.rect.width, l.sheet.height as u32);
            for (r, _) in &l.buttons {
                assert_eq!(r.intersection(whole), Some(*r));
            }
            let field = l.input().map(|field| (field.x + 5, field.y + 5));
            if let Some((x, y)) = field.filter(|&(x, y)| l.rect.contains(x, y)) {
                scene.event(Event::Move(x, y), 0);
                assert_eq!(scene.cursor(), Cursor::Text);
            }
            scene.event(Event::Move(l.rect.x + 1, l.rect.y + 1), 0);
            assert_eq!(scene.cursor(), Cursor::Default);
            let (r, _) = l
                .buttons
                .iter()
                .find(|(_, b)| matches!(b, Button::Relation(_)))
                .unwrap();
            scene.event(Event::Move(r.x + 5, r.y + 5), 0);
            assert_eq!(scene.cursor(), Cursor::Pointer);
            for e in [Event::Down, Event::Up] {
                scene.event(e, 0);
            }
            let Some(Action::Social(op)) = scene.take_action() else {
                panic!()
            };
            assert!(matches!(
                (relation, op),
                ("incoming", Op::Accept(_))
                    | ("blocked", Op::Unblock(_))
                    | ("invite", Op::Invite(_))
                    | ("outgoing", Op::Dismiss(_))
            ));
            // Pressed, it has done its part; the panel stays shut.
            assert!(scene.shell.card.is_none() && !scene.social.open);
            assert!(scene.shell.relation.is_some());
        }
    }
}

#[test]
#[ignore = "CPU benchmark and optional STELLARR_PROFILE_DIR snapshots"]
fn profile_capture() {
    for (w, h) in [(320, 700), (680, 680), (1280, 800)] {
        for relation in ["incoming", "blocked", "invite"] {
            let scene = fixture(w, h, relation);
            if let Some(dir) = std::env::var_os("STELLARR_PROFILE_DIR") {
                let mut s = Surface::new(w, h);
                scene.draw(&mut s);
                let mut f = std::io::BufWriter::new(
                    std::fs::File::create(
                        std::path::Path::new(&dir).join(format!("native-{relation}-{w}.ppm")),
                    )
                    .unwrap(),
                );
                write!(f, "P6\n{w} {h}\n255\n").unwrap();
                for p in s.pixels().as_chunks::<4>().0 {
                    f.write_all(&p[..3]).unwrap()
                }
            }
            if relation != "incoming" {
                continue;
            }
            let mut s = Surface::recorder(w, h);
            let mut times = vec![];
            for i in 0..110 {
                s.reset();
                let start = std::time::Instant::now();
                scene.paint_card(&mut s);
                std::hint::black_box(s.commands());
                if i >= 10 {
                    times.push(start.elapsed().as_micros())
                }
            }
            times.sort_unstable();
            println!("profile {w} p50={} p95={} us", times[49], times[94]);
        }
    }
}

#[test]
fn profile_mouse_rechecks_request_and_avatar_opens_draft() {
    let mut scene = fixture(1280, 800, "incoming");
    let l = scene.card_layout().unwrap();
    let (b, _) = l
        .buttons
        .iter()
        .find(|(_, b)| matches!(b, Button::Relation(Op::Accept(_))))
        .unwrap();
    scene.event(Event::Move(b.x + 5, b.y + 5), 0);
    scene.event(Event::Down, 0);
    scene.social.list.requests[0].id = "replacement".into();
    scene.event(Event::Up, 0);
    assert!(scene.take_action().is_none());
    scene.event(Event::Key(Key::Escape), 0);
    let x = scene.geometry.viewport.x + scene.geometry.padding() + 15;
    let y = scene.row_y(1) + scene.room().messages[1].face_top(scene.appearance.style) as i32 + 8;
    for event in [Event::Move(x, y), Event::Down, Event::Up] {
        scene.event(event, 0);
    }
    assert!(scene.shell.card.is_some());
    scene.take_action();
    scene.event(Event::Text("secret".into()), 0);
    scene.event(Event::Preedit("private".into()), 0);
    scene.social_result(View::AccountChanged);
    assert!(scene.shell.card.is_none() && scene.preedit.is_empty());
    assert!(scene.rooms[0].draft.body.is_empty());
}
#[test]
fn profile_facts_are_scoped_to_the_current_person() {
    let mut scene = fixture(680, 680, "invite");
    let old_id = scene.shell.members[1].id.clone();
    scene.show_card(2);
    scene.social_result(View::Profile(
        old_id,
        Some("/assets/stale".into()),
        Some(Membership {
            role: "Old".into(),
            color: "#ffffff".into(),
            joined_at: String::new(),
        }),
    ));
    let c = scene.shell.card.as_ref().unwrap();
    assert_eq!(c.id, scene.shell.members[2].id);
    assert!(c.facts.is_none());
}

#[test]
#[ignore = "matched synthetic catalog captures"]
fn emoji_capture() {
    use stellarr_client::images::emoji::{Catalog, Icon};
    let Some(dir) = std::env::var_os("STELLARR_EMOJI_DIR") else {
        return;
    };
    let dir = std::path::Path::new(&dir);
    let mut pixels = vec![];
    for y in -12..12 {
        for x in -12..12 {
            let d = x * x + y * y;
            let color = if d > 121 {
                [0, 0, 0, 0]
            } else if ((x == -4 || x == 4) && (-4..=-1).contains(&y))
                || (x * x <= 25 && y == 5 - x * x / 9)
            {
                [40, 22, 10, 255]
            } else if d > 85 {
                [255, 133, 33, 255]
            } else {
                [255, 213, 45, 255]
            };
            pixels.extend_from_slice(&color);
        }
    }
    std::fs::write(dir.join("sun.rgba"), &pixels).unwrap();
    let icon = std::sync::Arc::new(Icon::new(24, 24, pixels));
    for (w, h) in [(320, 700), (1280, 800)] {
        let mut scene = fixture(w, h, "emoji");
        scene.emoji_images(Catalog::from([("sun".into(), icon.clone())]));
        for view in ["profile", "chat", "picker"] {
            if view == "chat" {
                scene.shell.card = None;
            }
            if view == "picker" {
                scene.activate(Control::Emoji);
                scene.channel_emoji(&[":sun:".into()]);
            }
            let mut s = Surface::new(w, h);
            scene.draw(&mut s);
            std::fs::write(dir.join(format!("native-{view}-{w}.rgba")), s.pixels()).unwrap();
        }
    }
}

#[test]
fn emoji_profile_link_requires_matching_press_and_a_fresh_server_starts_empty() {
    use stellarr_client::images::emoji::{Catalog, Icon};
    let mut scene = fixture(320, 700, "emoji");
    let icon = std::sync::Arc::new(Icon::new(1, 1, vec![255; 4]));
    let catalog = Catalog::from([("sun".into(), icon)]);
    scene.emoji_images(catalog.clone());
    let first = scene.room().messages[0].rich.as_deref().unwrap() as *const _;
    scene.emoji_images(catalog);
    assert_eq!(
        first,
        scene.room().messages[0].rich.as_deref().unwrap() as *const _
    );
    let l = scene.card_layout().unwrap();
    let link = |(_, b): &&(Rect, Button)| matches!(b, Button::Link(..));
    let r = l.buttons.iter().find(link).unwrap().0;
    let (x, y) = (r.x + 2, r.y + 10);
    scene.event(Event::Move(x, y), 0);
    scene.event(Event::Down, 0);
    scene.event(Event::Move(x, y - 26), 0);
    scene.event(Event::Up, 0);
    assert!(scene.shell.card.is_some());
    scene.event(Event::Move(x, y), 0);
    scene.event(Event::Down, 0);
    scene.event(Event::Up, 0);
    assert!(scene.shell.card.is_none());
    let opened = Action::OpenWeb("https://example.org/".into());
    assert_eq!(scene.take_action(), Some(opened));
    let next = ChatScene::connected(
        320,
        700,
        "Other".into(),
        "Me".into(),
        vec!["general".into()],
    );
    assert!(next.images.emoji.is_empty());
}

/// Presses at the middle of `r`.
fn press(scene: &mut ChatScene, r: Rect) {
    let (x, y) = (r.x + r.width as i32 / 2, r.y + r.height as i32 / 2);
    for e in [Event::Move(x, y), Event::Down, Event::Up] {
        scene.event(e, 0);
    }
}

#[test]
fn a_card_is_written_on_in_larger_words_under_a_finger() {
    for (w, coarse, size) in [(1280, false, 13), (1280, true, 16), (680, false, 16)] {
        let mut scene = fixture(w, 800, "invite");
        scene.shell.coarse = coarse;
        let field = scene.card_layout().unwrap().input().unwrap();
        press(&mut scene, field);
        scene.event(Event::Text("raz dwa".into()), 0);
        let after = |words| field.x + Face::new(size, 400).width(words) as i32;
        assert_eq!(scene.profile_ime().unwrap().0, after("raz dwa"));
        // A press puts the caret between the letters drawn there.
        scene.event(Event::Move(after("raz "), field.y + 5), 0);
        scene.event(Event::Down, 0);
        scene.event(Event::Up, 0);
        assert_eq!(scene.profile_ime().unwrap().0, after("raz "));
    }
}

#[test]
fn what_is_written_on_a_card_is_copied_from_the_field_s_menu() {
    let mut scene = fixture(1280, 800, "invite");
    let field = scene.card_layout().unwrap().input().unwrap();
    press(&mut scene, field);
    scene.event(Event::Text("raz dwa".into()), 0);
    scene.event(Event::Key(Key::SelectAll), 0);
    scene.event(Event::Move(field.x + 5, field.y + 5), 0);
    scene.event(Event::Secondary, 0);
    assert!(scene.field_menu.is_open());
    // Past the entry that cuts.
    for key in [Key::Down, Key::Down, Key::Enter] {
        scene.event(Event::Key(key), 0);
    }
    assert_eq!(scene.take_action(), Some(Action::Copy("raz dwa".into())));
    assert!(scene.shell.card.is_some());
}

#[test]
fn a_card_stands_beside_what_it_hangs_off() {
    let window = (1000, 700);
    let at = |x, y, w, h| place(Rect::new(x, y, w, h), 320, 300, window);
    assert_eq!(at(100, 50, 40, 40), (148, 50));
    // No room on the right, then on neither side.
    assert_eq!(at(700, 50, 40, 40), (372, 50));
    assert_eq!(
        place(Rect::new(20, 50, 280, 40), 320, 300, (360, 700)),
        (20, 98)
    );
    // Wider than the card: under it, over it once that is the roomier side.
    assert_eq!(at(20, 50, 700, 40), (20, 98));
    assert_eq!(at(20, 600, 700, 40), (20, 292));
    // Never past an edge.
    assert_eq!(at(100, 650, 40, 40), (148, 388));
}

/// Chrome's rows for such a card, from its top: the name, the facts' block,
/// the field and the foot. In the list of people the card stands 0.4 px
/// higher than on a whole pixel, and an uploaded picture hangs lower.
#[test]
fn a_card_has_its_parts_where_chrome_has_them() {
    let rows = |scene: &ChatScene| {
        let s = scene.card_layout().unwrap().sheet;
        let (from, to) = s.facts.unwrap();
        [s.face, s.texts[0].y, from, to, s.field.unwrap().y, s.height]
    };
    let mut scene = fixture(1280, 800, "invite");
    assert_eq!(rows(&scene), [56, 139, 249, 312, 324, 384]);
    scene.shell.members[1].avatar_url = Some("/assets/face".into());
    assert_eq!(rows(&scene), [65, 141, 251, 314, 326, 386]);

    let mut scene = fixture(1280, 800, "invite");
    let facts = scene.shell.card.as_mut().unwrap().facts.take();
    scene.show_roster(true);
    scene.relayout();
    scene.show_card(1);
    scene.shell.card.as_mut().unwrap().facts = facts;
    assert_eq!(rows(&scene), [56, 139, 248, 312, 324, 384]);
    // Beside the button in the row, which starts at the face.
    let l = scene.card_layout().unwrap();
    assert_eq!(l.rect.x + WIDTH as i32 + GAP, l.anchor.x + 8);
    assert_eq!(l.rect.y, l.anchor.y);
    // Held by the window's edge it is on a whole pixel again.
    scene.resize(1280, l.rect.y as u32 + 384);
    assert_eq!(rows(&scene), [56, 139, 249, 312, 324, 384]);

    // "Since" does not fit beside the rest of its caption: 17.6 px more.
    for (locale, lines) in [
        (Locale::En, ["ON THE SERVER", "SINCE"]),
        (Locale::De, ["AUF DEM SERVER", "SEIT"]),
    ] {
        sign_in(locale);
        let scene = fixture(1280, 800, "invite");
        assert_eq!(rows(&scene), [56, 139, 249, 330, 342, 402]);
        let texts = scene.card_layout().unwrap().sheet.texts;
        assert!(
            texts
                .windows(2)
                .any(|t| [t[0].text.as_str(), t[1].text.as_str()] == lines)
        );
    }
    sign_in(Locale::Pl);
}

#[test]
fn a_role_has_the_colour_the_server_gave_it() {
    let mut scene = fixture(1280, 800, "invite");
    let id = scene.shell.members[1].id.clone();
    for (color, want) in [
        ("oklch(0.70 0.02 277)", rgb(155, 158, 171)),
        ("#93abbc", rgb(147, 171, 188)),
        ("#777", rgb(119, 119, 119)),
        ("grey-ish", INK),
    ] {
        let facts = Membership {
            role: "Fotograf".into(),
            color: color.into(),
            joined_at: "2026-03-19".into(),
        };
        scene.profile_facts(&id, Some(facts));
        let (_, _, ink) = scene.card_layout().unwrap().sheet.role.unwrap();
        assert_eq!(ink, want, "{color}");
    }
}

#[test]
fn a_press_beside_the_card_lands_where_it_was_made() {
    let mut scene = fixture(1280, 800, "invite");
    let room = |scene: &ChatScene| {
        let on = |(c, _): &(Control, Rect)| *c == Control::Channel(1);
        scene.controls().into_iter().find(on).unwrap().1
    };
    let r = room(&scene);
    press(&mut scene, r);
    assert!(scene.shell.card.is_none());
    assert_eq!(scene.active, 1);

    // What it hangs off only closes it.
    let mut scene = fixture(1280, 800, "invite");
    let anchor = scene.card_layout().unwrap().anchor;
    press(&mut scene, anchor);
    assert!(scene.shell.card.is_none());
}

#[test]
fn the_card_follows_its_message_and_goes_with_it() {
    let mut scene = fixture(1280, 800, "invite");
    let before = scene.card_layout().unwrap();
    let row = |scene: &ChatScene| scene.row_y(1);
    let was = row(&scene);
    scene.resize(1280, 700);
    // It follows the message to its new place.
    let after = scene.card_layout().unwrap();
    assert_eq!(after.anchor.y - before.anchor.y, row(&scene) - was);
    let message = scene.rooms[0].messages[1].remote.as_mut();
    message.unwrap().id = "another".into();
    assert!(scene.card_rect().is_none());
    scene.event(Event::Tab { reverse: false }, 0);
    assert!(scene.shell.card.is_none());
}

/// Where the pointer has to be for the place before letter `k` of `text`
/// among the words on the card, down where a link in its line is one too:
/// that is as tall as its letters, the line a little taller.
fn letter(scene: &ChatScene, text: &str, k: usize) -> (i32, i32) {
    let (x, y) = spot(scene, List::Card, 0, text, k);
    (x, y + 4)
}

/// The texts are the ones Chrome 159 gave for two such paragraphs.
#[test]
fn the_words_on_a_card_are_copied_as_chrome_copies_them() {
    let mut scene = fixture(1280, 800, "invite");
    let bio = "Lubię fotografię i nocne spacery.";
    let (status, said) = (letter(&scene, "W górach", 2), letter(&scene, "Lubię", 2));
    let l = scene.card_layout().unwrap();
    let (left, right) = (l.rect.x + 3, l.rect.x + l.rect.width as i32 - 3);
    let name = (said.0, l.rect.y + 140);
    let facts = (said.0, l.rect.y + l.sheet.facts.unwrap().0 + 10);
    let whole = format!("górach\n\n{bio}");
    for (from, to, want) in [
        (status, letter(&scene, "górach", 3), "gór"),
        (status, said, "górach\n\nLu"),
        (said, status, "górach\n\nLu"),
        // Past the words it stays with the nearest.
        (said, name, "W górach\n\nLu"),
        (status, facts, &whole),
        // It starts beside the letters too.
        ((left, status.1), status, "W "),
        ((right, status.1), said, "\nLu"),
    ] {
        drag(&mut scene, from, to);
        assert_eq!(copied(&mut scene).as_deref(), Some(want), "{from:?} {to:?}");
    }
    for (at, n, want) in [
        (status, 2, "górach"),
        (letter(&scene, "nocne", 2), 2, "nocne"),
        ((right, said.1), 2, "."),
        (status, 3, "W górach\n\n"),
        (said, 3, bio),
    ] {
        clicks(&mut scene, at, n);
        assert_eq!(copied(&mut scene).as_deref(), Some(want), "{at:?} {n}");
    }
    clicks(&mut scene, status, 1);
    assert_eq!(copied(&mut scene), None);
    scene.hold_shift(true);
    clicks(&mut scene, said, 1);
    assert_eq!(copied(&mut scene).as_deref(), Some("górach\n\nLu"));
    // An arrow with Shift carries it on, and the card stays.
    scene.event(Event::Extend(Key::Right), 0);
    assert_eq!(copied(&mut scene).as_deref(), Some("górach\n\nLub"));
    // Other words end it.
    scene.shell.members[1].custom_status = Some("W domu".into());
    assert_eq!(copied(&mut scene), None);
}

#[test]
fn what_a_bot_s_card_says_is_selected_like_a_status() {
    let mut scene = fixture(1280, 800, "invite");
    let posted = Posted {
        kind: Integration::Bot,
        name: "Bot".into(),
        answer: Answer::Waiting,
    };
    let anchor = Anchor::Fixed(Rect::new(300, 200, 40, 40));
    scene.show_posted("bot".into(), posted, anchor);
    let word = letter(&scene, "komendy", 2);
    clicks(&mut scene, word, 2);
    assert_eq!(copied(&mut scene).as_deref(), Some("komendy"));
    clicks(&mut scene, word, 3);
    let note = "Program, który odpowiada na komendy albo publikuje wiadomości. Nie jest członkiem serwera.\n\n";
    assert_eq!(copied(&mut scene).as_deref(), Some(note));
}

#[test]
fn ctrl_a_beside_a_card_s_field_takes_the_messages_and_its_words() {
    let mut scene = fixture(1280, 800, "invite");
    let all = |scene: &mut ChatScene| {
        scene.event(Event::Key(Key::SelectAll), 0);
        copied(scene)
    };
    let both = all(&mut scene).unwrap();
    // It leaves the card open, whose words go with it.
    assert!(scene.shell.card.is_some());
    scene.event(Event::Key(Key::Escape), 0);
    assert!(scene.shell.card.is_none());
    let messages = copied(&mut scene).unwrap();
    let card = both.strip_prefix(&*messages).unwrap();
    assert!(card.starts_with('\n') && card.contains("Lubię"), "{card}");
    assert!(!messages.contains("Lubię"), "{messages}");
    scene.event(Event::Key(Key::SelectAll), 0);
    assert_eq!(copied(&mut scene).as_deref(), Some(&*messages));
    // A press on the card's words ends all of it, once it is let go.
    scene.show_card(1);
    let word = letter(&scene, "Lubię", 1);
    assert_eq!(all(&mut scene).as_deref(), Some(&*both));
    clicks(&mut scene, word, 1);
    assert_eq!(copied(&mut scene), None);
    // With Shift nothing goes on from the messages into the card.
    all(&mut scene);
    scene.clicks.forget();
    scene.hold_shift(true);
    clicks(&mut scene, word, 1);
    assert_eq!(copied(&mut scene), None);
    scene.hold_shift(false);
    // A call has no messages, but the card over it has words.
    scene.voice = Some(stellarr_client::voice::fixture());
    scene.activate(Control::Voice(0));
    assert!(scene.room_in_call());
    let posted = Posted {
        kind: Integration::Bot,
        name: "Bot".into(),
        answer: Answer::Waiting,
    };
    let anchor = Anchor::Fixed(Rect::new(300, 200, 40, 40));
    scene.show_posted("bot".into(), posted, anchor);
    let words = "Program, który odpowiada na komendy albo publikuje wiadomości. Nie jest członkiem serwera.\n\nWczytywanie…";
    assert_eq!(all(&mut scene).as_deref(), Some(words));
}

#[test]
fn a_reader_hears_a_card_as_its_page_has_it() {
    use stellarr_client::images::emoji::{Catalog, Icon};
    let read = |scene: &ChatScene| -> Vec<(Role, String)> {
        let items = Snapshot::new(1., None, Some(scene)).items;
        let card = items.iter().position(|i| i.node.role() == Role::Dialog);
        let inside = items.iter().filter(|i| i.inside == card);
        let named = inside.map(|i| {
            let words = i.node.label().or(i.node.value());
            (i.node.role(), words.unwrap_or_default().to_owned())
        });
        named.collect()
    };
    let mut scene = fixture(1280, 800, "outgoing");
    scene.shell.members[1].bio =
        Some("**Fotografia** i spacery :sun: [Album](https://example.org)".into());
    let icon = std::sync::Arc::new(Icon::new(1, 1, vec![255; 4]));
    scene.emoji_images(Catalog::from([("sun".into(), icon)]));
    let since = profile_date("2026-03-19").unwrap();
    let want = [
        (Role::Button, "Anuluj zaproszenie do Emil Polak"),
        (Role::Heading, "Emil Polak"),
        (Role::Label, "@emil on/jego"),
        (Role::Label, "W górach"),
        // The words come whole, then the link among them.
        (Role::Label, "Fotografia i spacery :sun: Album"),
        (Role::Link, "Album"),
        (Role::Heading, web!("profile.roles")),
        (Role::Label, "Fotograf"),
        (Role::Heading, web!("profile.onServerSince")),
        (Role::Label, &*since),
        (Role::Label, web!("profile.pendingNote")),
        (Role::TextInput, "Napisz do Emil Polak"),
    ];
    let want = want.map(|(role, words)| (role, words.to_owned()));
    assert_eq!(read(&scene), want);
    // A bot's card that could not be read says so at once, and once.
    let posted = Posted {
        kind: Integration::Bot,
        name: "Bot".into(),
        answer: Answer::Refused,
    };
    let anchor = Anchor::Fixed(Rect::new(300, 200, 40, 40));
    scene.show_posted("bot".into(), posted, anchor);
    let failed = web!("integration.card.failed");
    let last = read(&scene).pop().unwrap();
    assert_eq!(last, (Role::Status, failed.to_owned()));
    let said = read(&scene).into_iter().filter(|(_, w)| w == failed);
    assert_eq!(said.count(), 1);
}

#[test]
fn a_drag_over_a_card_s_link_opens_nothing_and_a_press_opens_it() {
    use stellarr_client::images::emoji::{Catalog, Icon};
    let mut scene = fixture(1280, 800, "emoji");
    let icon = std::sync::Arc::new(Icon::new(1, 1, vec![255; 4]));
    scene.emoji_images(Catalog::from([("sun".into(), icon)]));
    let (link, word) = (letter(&scene, "Album", 3), letter(&scene, "Fotografia", 4));
    for (from, to) in [(link, word), (word, link)] {
        drag(&mut scene, from, to);
        assert!(scene.take_action().is_none() && scene.shell.card.is_some());
        let text = copied(&mut scene);
        assert_eq!(text.as_deref(), Some("grafia i spacery :sun: Alb"));
    }
    // A hand that slips a little still presses.
    drag(&mut scene, link, (link.0 + 3, link.1));
    let opened = Action::OpenWeb("https://example.org/".into());
    assert_eq!(scene.take_action(), Some(opened));
    assert!(scene.shell.card.is_none());
}

#[test]
fn a_card_and_the_messages_under_it_have_one_selection() {
    let mut scene = fixture(1280, 800, "invite");
    scene.event(Event::Key(Key::Escape), 0);
    let word = spot(&scene, List::Front, 0, "nocny", 2);
    clicks(&mut scene, word, 2);
    // Neither the card nor a press on the name there ends it.
    scene.show_card(1);
    let r = scene.card_rect().unwrap();
    clicks(&mut scene, (r.x + 20, r.y + 140), 1);
    assert_eq!(copied(&mut scene).as_deref(), Some("nocny"));
    let status = letter(&scene, "górach", 2);
    clicks(&mut scene, status, 2);
    assert_eq!(copied(&mut scene).as_deref(), Some("górach"));
    // It goes with its card.
    scene.event(Event::Key(Key::Escape), 0);
    assert_eq!(copied(&mut scene), None);
    scene.show_card(1);
    assert_eq!(copied(&mut scene), None);
}

#[test]
fn a_card_s_field_and_its_words_take_turns() {
    let mut scene = fixture(1280, 800, "invite");
    let field = scene.card_layout().unwrap().input().unwrap();
    press(&mut scene, field);
    scene.event(Event::Text("raz".into()), 0);
    let status = letter(&scene, "górach", 2);
    clicks(&mut scene, status, 2);
    // The keyboard is not the field's any more.
    scene.event(Event::Text("dwa".into()), 0);
    let written = |scene: &ChatScene| scene.shell.card.as_ref().unwrap().draft.body.clone();
    assert_eq!(written(&scene), "raz");
    assert_eq!(copied(&mut scene).as_deref(), Some("górach"));
    press(&mut scene, field);
    assert_eq!(copied(&mut scene), None);
    scene.event(Event::Text("dwa".into()), 0);
    assert_eq!(written(&scene), "razdwa");
}

#[test]
fn the_field_of_a_card_selects_with_the_pointer_and_takes_changes_back() {
    let mut scene = fixture(1280, 800, "invite");
    let l = scene.card_layout().unwrap();
    let field = l.input().unwrap();
    press(&mut scene, field);
    let all = "raz dwa trzy";
    scene.event(Event::Text(all.into()), 0);
    // Where the letter at `k` begins.
    let at = |k: usize| (field.x + l.hand.reach(all, k), field.y + 10);
    let field_of = |scene: &ChatScene| {
        let draft = &scene.shell.card.as_ref().unwrap().draft;
        (draft.body.clone(), draft.selection())
    };

    drag(&mut scene, at(4), at(7));
    assert_eq!(copied(&mut scene).as_deref(), Some("dwa"));
    drag(&mut scene, at(7), at(4));
    assert_eq!(copied(&mut scene).as_deref(), Some("dwa"));
    // On past the card, which stays open where the button comes up.
    let far = (scene.geometry.w as i32 - 2, 2);
    assert!(!l.rect.contains(far.0, far.1));
    drag(&mut scene, at(4), far);
    assert_eq!(copied(&mut scene).as_deref(), Some("dwa trzy"));

    clicks(&mut scene, at(5), 2);
    assert_eq!(copied(&mut scene).as_deref(), Some("dwa"));
    clicks(&mut scene, at(5), 3);
    assert_eq!(copied(&mut scene).as_deref(), Some(all));
    // From the second press on a drag goes by words.
    let now = 60_000;
    let (x, y) = at(5);
    for e in [Event::Move(x, y), Event::Down, Event::Up, Event::Down] {
        scene.event(e, now);
    }
    scene.event(Event::Move(at(9).0, far.1), now);
    assert_eq!(scene.cursor(), Cursor::Text);
    scene.event(Event::Up, now);
    assert_eq!(field_of(&scene), (all.into(), 4..12));

    scene.event(Event::Text("x".into()), now);
    assert_eq!(field_of(&scene), ("raz x".into(), 5..5));
    scene.event(Event::Key(Key::Undo), now);
    assert_eq!(field_of(&scene), (all.into(), 4..12));
    scene.event(Event::Key(Key::Undo), now);
    assert_eq!(field_of(&scene), (String::new(), 0..0));
    for _ in 0..2 {
        scene.event(Event::Key(Key::Redo), now);
    }
    assert_eq!(field_of(&scene), ("raz x".into(), 5..5));
}

#[test]
fn a_card_shows_a_text_beam_on_its_words_alone() {
    let mut scene = fixture(1280, 800, "emoji");
    let r = scene.card_rect().unwrap();
    let (word, link) = (letter(&scene, "W górach", 3), letter(&scene, "Album", 2));
    let beside = (r.x + r.width as i32 - 5, word.1);
    for ((x, y), want) in [
        (word, Cursor::Text),
        (link, Cursor::Pointer),
        (beside, Cursor::Default),
        ((r.x + 20, r.y + 140), Cursor::Default),
    ] {
        scene.event(Event::Move(x, y), 0);
        assert_eq!(scene.cursor(), want, "{x} {y}");
    }
    // It stays wherever a drag goes.
    let name = (r.x + 20, r.y + 140);
    for event in [
        Event::Move(word.0, word.1),
        Event::Down,
        Event::Move(name.0, name.1),
    ] {
        scene.event(event, 0);
    }
    assert_eq!(scene.cursor(), Cursor::Text);
}

#[test]
fn a_drag_past_a_low_card_scrolls_it() {
    let mut scene = fixture(320, 220, "invite");
    let c = scene.shell.card.as_mut().unwrap();
    c.anchor = Anchor::Fixed(Rect::new(60, 60, 40, 40));
    c.scroll = 100;
    let (x, y) = letter(&scene, "górach", 0);
    let l = scene.card_layout().unwrap();
    assert!(l.at < l.limit);
    for event in [
        Event::Move(x, y),
        Event::Down,
        Event::Move(x + 5, l.rect.y + l.rect.height as i32 + 5),
    ] {
        scene.event(event, 0);
    }
    for frame in 1..200 {
        scene.tick(16 * frame);
    }
    let l = scene.card_layout().unwrap();
    assert_eq!(l.at, l.limit);
    scene.event(Event::Up, 3200);
    let text = "górach\n\nLubię fotografię i nocne spacery.";
    assert_eq!(copied(&mut scene).as_deref(), Some(text));
}

#[test]
fn what_is_selected_on_a_card_lies_on_a_band_of_its_own() {
    let mut scene = fixture(1280, 800, "invite");
    let mut plain = Surface::new(1280, 800);
    scene.draw(&mut plain);
    let (from, to) = (letter(&scene, "W górach", 0), letter(&scene, "górach", 4));
    drag(&mut scene, from, to);
    let mut picked = Surface::new(1280, 800);
    scene.draw(&mut picked);
    let card = scene.pick_card_words().unwrap();
    let pixel = |s: &Surface, y: i32| -> [u8; 3] {
        let at = 4 * (y * 1280 + card.left) as usize;
        s.pixels()[at..at + 3].try_into().unwrap()
    };
    // The status' line from its top to its foot; the bio's has none.
    let top = card.top + 8;
    for y in [top, top + 20] {
        let [r, g, b] = pixel(&picked, y);
        assert!(b > 120 && b > r + 60 && b > g + 40, "{r} {g} {b}");
    }
    let bio = top + 21 + 4;
    assert_eq!(pixel(&picked, bio), pixel(&plain, bio));
}

/// `.roster-list:focus-within`: a card over the list has the focus itself.
#[test]
fn the_lists_bar_waits_while_a_card_has_the_keyboard() {
    let mut scene = fixture(1440, 800, "none");
    scene.event(Event::Key(Key::Escape), 0);
    scene.pointer = None;
    scene.focus.focused = Some(Control::Person(1));
    assert!(scene.people_bar());
    scene.event(Event::Key(Key::Enter), 0);
    assert!(scene.shell.card.is_some() && !scene.people_bar());
    scene.event(Event::Key(Key::Escape), 0);
    assert!(scene.shell.card.is_none() && scene.people_bar());
}

/// `viewIn` as a card opens. It has no way out, as on the web.
#[test]
fn a_card_comes_in_and_is_gone_at_once() {
    use stellarr_ui::motion::{Reduce, STANDARD};
    let mut scene = fixture(1280, 800, "invite");
    scene.steady_caret();
    // Without a clock it waits for the scene on the banner, which would have
    // the frames below look for it.
    scene.paint_card(&mut Surface::recorder(1280, 800));
    let mut s = Surface::recorder(1280, 800);
    // The groups on their way, whether anything is drawn, and whether the
    // next frame changes it.
    let mut draw = |scene: &ChatScene, now| {
        s.frame(now, Reduce::Off);
        s.reset();
        scene.paint_card(&mut s);
        let groups: Vec<f32> = s.layers().iter().map(|l| l.opacity).collect();
        let drawn = !s.commands().is_empty();
        (groups, drawn, s.next_frame() == Some(now))
    };
    let half = vec![STANDARD.at(0.5)];
    let rests = (vec![], true, false);
    assert!(!draw(&scene, 0).1);
    assert_eq!(draw(&scene, 70), (half.clone(), true, true));
    assert_eq!(draw(&scene, 140), rests);
    // A button on the banner turns in 90 ms.
    let l = scene.card_layout().unwrap();
    let invite = |b: &Button| matches!(b, Button::Relation(Op::Invite(_)));
    let r = l.buttons.iter().find(|(_, b)| invite(b)).unwrap().0;
    scene.event(Event::Move(r.x + 5, r.y + 5), 0);
    let turns = [1000, 1045, 1090].map(|now| draw(&scene, now).2);
    assert_eq!(turns, [true, true, false]);
    // Another person's card comes in anew.
    scene.pointer = None;
    scene.show_card(2);
    assert!(!draw(&scene, 2000).1);
    assert_eq!(draw(&scene, 2070).0, half);
    scene.event(Event::Key(Key::Escape), 0);
    assert!(scene.shell.card.is_none());
    assert_eq!(draw(&scene, 2080), (vec![], false, false));
}
