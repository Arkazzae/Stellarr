use super::*;
use stellarr_client::social::{Encryption, Message, Request, State};

fn person(id: &str, name: &str, presence: &str) -> User {
    let mut u = User {
        id: id.into(),
        username: id.into(),
        display_name: name.into(),
        ..Default::default()
    };
    u.profile.presence = presence.into();
    u
}
fn said(author: &User, content: &str, ago: i64) -> Message {
    let at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
        - ago;
    Message {
        decrypted: false,
        id: format!("m{ago}"),
        channel_id: "dm".into(),
        author: author.clone(),
        content: content.into(),
        created_at: iso(at),
        encrypted: None,
        system: None,
        attachments: vec![],
    }
}
/// Seconds since the epoch as UTC ISO 8601, without a date library.
fn iso(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let rest = secs.rem_euclid(86_400);
    // Civil from days, after Howard Hinnant's algorithm.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rest / 3600,
        rest / 60 % 60,
        rest % 60
    )
}
fn list() -> State {
    let maja = person("maja", "Maja Nowak", "online");
    let leon = person("leon", "Leon Król", "idle");
    let ola = person("ola", "Ola Duda", "offline");
    let plain = Some(Encryption {
        state: "off".into(),
        requested_by_id: None,
        enabled_at: None,
        current_epoch_id: None,
    });
    let me = person("ja", "Ja", "online");
    let mut sealed = said(&leon, "", 3 * 3600);
    sealed.encrypted = Some(Default::default());
    State {
        conversations: vec![
            Conversation {
                id: "dm1".into(),
                peer: maja.clone(),
                unread: 120,
                encryption: plain.clone(),
                last_message: Some(said(&maja, "Widzimy się\n w sobotę?", 300)),
            },
            Conversation {
                id: "dm2".into(),
                peer: leon,
                unread: 0,
                encryption: Some(Encryption {
                    state: "on".into(),
                    requested_by_id: None,
                    enabled_at: Some("2026".into()),
                    current_epoch_id: Some("e".into()),
                }),
                last_message: Some(sealed),
            },
            Conversation {
                id: "dm3".into(),
                peer: ola,
                unread: 0,
                encryption: plain,
                last_message: Some(said(&me, "Do jutra", 30 * 3600)),
            },
        ],
        requests: vec![Request {
            id: "r".into(),
            direction: "incoming".into(),
            user: person("ania", "Ania", "online"),
            sent_at: None,
        }],
        ..Default::default()
    }
}
fn scene(w: u32, h: u32) -> ChatScene {
    let mut scene = ChatScene::connected(
        w,
        h,
        "Klub".into(),
        "Ja".into(),
        vec!["ogólny".into(), "podróże".into()],
    );
    scene.me_id("ja".into());
    scene.open_social();
    scene.take_action();
    scene.social_result(View::List(list()));
    scene
}
fn rect(s: &ChatScene, b: &Button) -> Rect {
    s.social_buttons()
        .into_iter()
        .find(|(c, ..)| c == b)
        .expect("the button is on the rail")
        .1
}
fn click(s: &mut ChatScene, r: Rect) {
    for e in [Event::Move(r.x + 3, r.y + 4), Event::Down, Event::Up] {
        s.event(e, 0);
    }
}

#[test]
fn rail_lays_out_like_the_web_and_keeps_the_column_in_place() {
    let s = scene(1280, 800);
    assert_eq!(rect(&s, &Button::Exit), Rect::new(11, 12, 46, 46));
    assert_eq!(rect(&s, &Button::Server(0)), Rect::new(11, 79, 46, 46));
    assert_eq!(rect(&s, &Button::NewChat), Rect::new(272, 10, 32, 32));
    assert_eq!(rect(&s, &Button::Find), Rect::new(76, 60, 232, 32));
    assert_eq!(rect(&s, &Button::Friends), Rect::new(76, 100, 232, 32));
    for (i, id) in ["dm1", "dm2", "dm3"].into_iter().enumerate() {
        assert_eq!(
            rect(&s, &Button::Run(Op::Read(id.into(), None))),
            Rect::new(76, ROWS_Y + ROW_STEP * i as i32, 232, 44)
        );
    }
}

#[test]
fn rail_is_a_column_from_768_px_like_the_server_side() {
    let s = scene(768, 700);
    assert_eq!(s.side_width(), 316);
    assert_eq!(s.geometry.viewport.x, 316, "the server side agrees");
    let s = scene(767, 700);
    assert_eq!(s.side_width(), 0, "narrower windows keep the drawer");
    assert_eq!(s.geometry.viewport.x, 0);
}

#[test]
fn second_lines_say_what_the_web_says() {
    let mut s = scene(1280, 800);
    let line = |s: &ChatScene, i: usize| {
        let c = &s.social.list.conversations[i];
        s.preview(c, s.dm_in_call(&c.id))
    };
    assert_eq!(
        line(&s, 0),
        "Widzimy się w sobotę?",
        "one line, spaces folded"
    );
    assert_eq!(line(&s, 1), web!("e2ee.preview.sealed"));
    assert_eq!(line(&s, 2), "Ty: Do jutra");
    s.social
        .ringing
        .insert("dm2".into(), (1, Some("leon".into())));
    assert!(s.dm_in_call("dm2"));
    assert_eq!(line(&s, 1), web!("dm.callPreview"));
    s.social.ringing.insert("dm2".into(), (2, None));
    assert!(!s.dm_in_call("dm2"), "an empty call shows nothing");
    s.social.list.conversations[2].last_message = None;
    assert_eq!(line(&s, 2), web!("dm.firstMessage"));
    s.social.list.conversations[0]
        .last_message
        .as_mut()
        .unwrap()
        .content = " \n".into();
    assert_eq!(line(&s, 0), web!("dm.attachment"));
}

#[test]
fn new_conversation_opens_everyone_with_the_search_ready() {
    let mut s = scene(1280, 800);
    s.social.home.tab = Tab::Pending;
    s.social.home.query.insert("x");
    let r = rect(&s, &Button::NewChat);
    click(&mut s, r);
    assert!(s.social.open);
    assert!(s.social.home.tab == Tab::All && s.social.home.query.body.is_empty());
    assert!(s.take_action().is_none());
    s.social_result(View::Conversation(
        list(),
        "dm1".into(),
        stellarr_client::social::Page {
            messages: vec![],
            next_cursor: None,
        },
    ));
    s.social.home.tab = Tab::Online;
    let r = rect(&s, &Button::NewChat);
    click(&mut s, r);
    assert_eq!(s.take_action(), Some(Action::Social(Op::Refresh)));
    assert!(s.social.home.tab == Tab::All);
}

#[test]
fn lit_tile_goes_to_friends_and_a_server_tile_leaves() {
    let mut s = scene(1280, 800);
    s.social.home.tab = Tab::Blocked;
    let r = rect(&s, &Button::Exit);
    click(&mut s, r);
    assert!(s.social.open, "the conversations tile stays on this side");
    assert!(s.social.home.tab == Tab::Online);
    let r = rect(&s, &Button::Server(0));
    click(&mut s, r);
    assert!(!s.social.open, "a server tile goes back to that server");
}

#[test]
fn everything_below_the_header_scrolls_until_the_last_row_shows() {
    let mut s = scene(1280, 330);
    // Find, Friends and the caption scroll with the rows, as on the web.
    assert_eq!(s.rail_max_scroll(), 44);
    s.event(Event::Move(150, 200), 0);
    for _ in 0..5 {
        s.event(Event::Scroll(1), 0);
    }
    assert_eq!(s.social.home.rail_scroll, 44);
    let shown = |s: &ChatScene, b: &Button| s.social_buttons().iter().any(|(c, ..)| c == b);
    assert!(!shown(&s, &Button::Find), "the find field scrolled away");
    assert_eq!(rect(&s, &Button::Friends).y, FRIENDS_Y - 44);
    let last = rect(&s, &Button::Run(Op::Read("dm3".into(), None)));
    assert_eq!(last, Rect::new(76, ROWS_Y + 2 * ROW_STEP - 44, 232, 44));
    // A row half under the footer can still be reached by its visible part.
    let mut s = scene(1280, 250);
    let first = rect(&s, &Button::Run(Op::Read("dm1".into(), None)));
    assert_eq!((first.y, first.height), (ROWS_Y, 20));
    click(&mut s, first);
    assert_eq!(
        s.take_action(),
        Some(Action::Social(Op::Read("dm1".into(), None)))
    );
}

#[test]
fn rows_paint_unread_pill_lock_and_call() {
    let mut s = scene(1280, 800);
    s.social
        .ringing
        .insert("dm3".into(), (1, Some("ola".into())));
    let mut surface = Surface::new(1280, 800);
    s.draw(&mut surface);
    let px = |x: i32, y: i32| {
        let i = (y as usize * 1280 + x as usize) * 4;
        let p = &surface.pixels()[i..i + 3];
        (p[0], p[1], p[2])
    };
    let brand = (BRAND.r, BRAND.g, BRAND.b);
    let row = |i: i32| ROWS_Y + ROW_STEP * i;
    // The unread pill ends 8 px inside the row on the second line.
    assert_eq!(px(76 + 232 - 10, row(0) + 31), brand);
    let green = |(r, g, b): (u8, u8, u8)| g > r.saturating_add(60) && g > b.saturating_add(30);
    let phone = (76 + 232 - 22..76 + 232 - 8)
        .flat_map(|x| (row(2) + 25..row(2) + 39).map(move |y| (x, y)))
        .any(|(x, y)| green(px(x, y)));
    assert!(phone, "a call shows the phone in the live colour");
}

#[test]
#[ignore = "writes messages rail previews to STELLARR_PREVIEW_DIR"]
fn dm_rail_preview() {
    use std::io::Write;
    let dir = std::path::PathBuf::from(std::env::var_os("STELLARR_PREVIEW_DIR").unwrap());
    for (w, h) in [(320, 720), (680, 720), (770, 720), (1280, 800), (1440, 900)] {
        for name in ["home", "hover", "open", "empty"] {
            let mut s = scene(w, h);
            s.social
                .ringing
                .insert("dm3".into(), (1, Some("ola".into())));
            if s.side_width() == 0 {
                s.social.home.drawer = true;
            }
            match name {
                "hover" => {
                    let r = rect(&s, &Button::Run(Op::Read("dm2".into(), None)));
                    s.event(Event::Move(r.x + 4, r.y + 4), 0);
                    s.tick(100);
                    s.tick(200);
                }
                "open" => {
                    s.social_result(View::Conversation(
                        list(),
                        "dm1".into(),
                        stellarr_client::social::Page {
                            messages: vec![],
                            next_cursor: None,
                        },
                    ));
                    if s.side_width() == 0 {
                        s.social.home.drawer = true;
                    }
                }
                "empty" => {
                    s.social_result(View::List(State::default()));
                    if s.side_width() == 0 {
                        s.social.home.drawer = true;
                    }
                }
                _ => {}
            }
            let mut surface = Surface::new(w, h);
            s.draw(&mut surface);
            let mut file = std::io::BufWriter::new(
                std::fs::File::create(dir.join(format!("dm-{name}-{w}.ppm"))).unwrap(),
            );
            write!(file, "P6\n{w} {h}\n255\n").unwrap();
            for pixel in surface.pixels().as_chunks::<4>().0 {
                file.write_all(&pixel[..3]).unwrap()
            }
        }
    }
}

#[test]
fn rail_rows_fade_in_and_tiles_sink_as_on_the_web() {
    use crate::shell::SideKey;
    let mut s = scene(1280, 800);
    let row = rect(&s, &Button::Run(Op::Read("dm1".into(), None)));
    s.event(Event::Move(row.x + 3, row.y + 4), 0);
    s.rail_tick(1000);
    assert_eq!(s.side_hover(SideKey::Row(0)), 0);
    s.rail_tick(1045);
    let rising = s.side_hover(SideKey::Row(0));
    assert!(rising > 0 && rising < 255, "{rising}");
    assert!(!s.rail_tick(1090));
    assert_eq!(s.side_hover(SideKey::Row(0)), 255);
    let tile = rect(&s, &Button::Server(0));
    s.event(Event::Move(tile.x + 3, tile.y + 4), 2000);
    s.event(Event::Down, 2000);
    s.rail_tick(2000);
    s.rail_tick(2050);
    let held = s.side_press(SideKey::Server(0));
    assert!(held > 0 && held < 255, "{held}");
    assert!(s.side_hover(SideKey::Row(0)) < 255);
    s.rail_tick(2200);
    assert_eq!(s.side_press(SideKey::Server(0)), 255);
}
