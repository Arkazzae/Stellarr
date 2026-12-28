use super::*;
use crate::chat_ops::ActivityLayer;
use crate::shell::Call;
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
                held: false,
                program: None,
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
                held: false,
                program: None,
            },
            Conversation {
                id: "dm3".into(),
                peer: ola,
                unread: 0,
                encryption: plain,
                last_message: Some(said(&me, "Do jutra", 30 * 3600)),
                held: false,
                program: None,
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
/// Who the server says is in a private call.
fn roster(s: &mut ChatScene, id: &str, sequence: i64, people: &[&str]) {
    use stellarr_client::voice::{Member, Roster, Update};
    let participants = people.iter().map(|p| Member {
        user_id: (*p).into(),
        ..Default::default()
    });
    s.incoming_call(&Update::Roster(Roster {
        channel_id: id.into(),
        sequence,
        participants: participants.collect(),
    }));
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
    assert_eq!(rect(&s, &Button::NewChat), Rect::new(271, 10, 32, 32));
    assert_eq!(rect(&s, &Button::Find), Rect::new(76, 64, 231, 32));
    assert_eq!(rect(&s, &Button::Friends), Rect::new(76, 104, 231, 32));
    for (i, id) in ["dm1", "dm2", "dm3"].into_iter().enumerate() {
        assert_eq!(
            rect(&s, &Button::Run(Op::Read(id.into(), None))),
            Rect::new(76, 174 + 46 * i as i32, 231, 44)
        );
    }
    // A finger's Friends is a taller row, as every channel, and the
    // conversations go down with it.
    let mut s = s;
    s.pointer_coarse(true);
    assert_eq!(rect(&s, &Button::NewChat), Rect::new(259, 4, 44, 44));
    assert_eq!(rect(&s, &Button::Friends), Rect::new(76, 104, 231, 44));
    let first = Button::Run(Op::Read("dm1".into(), None));
    assert_eq!(rect(&s, &first), Rect::new(76, 186, 231, 44));
}

/// Maja's conversation is held while the list is read again.
#[test]
fn a_conversation_held_while_the_list_changes_is_the_one_that_opens() {
    let maja = Button::Run(Op::Read("dm1".into(), None));
    for (moved, opens) in [(false, true), (true, false)] {
        let mut s = scene(1280, 800);
        let r = rect(&s, &maja);
        for e in [Event::Move(r.x + 3, r.y + 4), Event::Down] {
            s.event(e, 0);
        }
        let mut now = list();
        if moved {
            // Ola writes, and stands above Maja from now on.
            now.conversations.rotate_right(1);
        }
        s.social_result(View::Sync(now));
        assert_eq!(rect(&s, &maja) == r, !moved);
        s.event(Event::Up, 0);
        let read = |a| matches!(a, Some(Action::Social(Op::Read(id, _))) if id == "dm1");
        assert_eq!(read(s.take_action()), opens);
    }
}

#[test]
fn a_drawer_under_360_px_leaves_its_scrim_a_strip_to_press() {
    let mut s = scene(359, 640);
    s.dm_drawer(true);
    assert_eq!(rect(&s, &Button::Exit).x, 7);
    assert_eq!(rect(&s, &Button::Friends), Rect::new(68, 116, 200, 32));
    click(&mut s, Rect::new(280, 300, 20, 20));
    assert!(!s.dm_rail_shown());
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
    // A call shows whoever is in it, two people and yourself alike.
    roster(&mut s, "dm2", 1, &["leon", "ja"]);
    roster(&mut s, "dm3", 1, &["ola"]);
    assert_eq!(line(&s, 1), web!("dm.callPreview"));
    assert_eq!(line(&s, 2), format!("Ty: {}", web!("dm.callPreview")));
    roster(&mut s, "dm2", 2, &[]);
    assert!(!s.dm_in_call("dm2"), "an empty call shows nothing");
    roster(&mut s, "dm3", 2, &[]);
    // A line about the encryption speaks for itself, about the reader.
    let line_of = |kind: &str| Some([("kind", kind)].into_iter().collect());
    let last = |s: &mut ChatScene, kind| {
        let c = &mut s.social.list.conversations[2];
        c.last_message.as_mut().unwrap().system = line_of(kind);
    };
    last(&mut s, "encryption_enabled");
    assert_eq!(line(&s, 2), web!("e2ee.line.enabled"));
    last(&mut s, "encryption_disabled");
    assert_eq!(line(&s, 2), web!("e2ee.line.disabledSelf"));
    s.social.list.conversations[2]
        .last_message
        .as_mut()
        .unwrap()
        .author = person("ola", "Ola Duda", "offline");
    last(&mut s, "encryption_requested");
    assert_eq!(line(&s, 2), "Ola Duda: prośba o szyfrowanie end-to-end");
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
fn a_row_says_the_newest_message_as_it_comes() {
    let mut s = scene(1280, 800);
    let row = |s: &ChatScene| {
        let mut all = s.social.list.conversations.iter();
        let i = all.position(|c| c.id == "dm3").unwrap();
        let c = &s.social.list.conversations[i];
        (i, c.unread, s.preview(c, false))
    };
    let arrival = |id: &str, by: &User, text: &str| Message {
        id: id.into(),
        channel_id: "dm3".into(),
        ..said(by, text, 0)
    };
    let ola = person("ola", "Ola Duda", "offline");
    s.incoming(arrival("n1", &ola, "Jednak dziś"));
    assert_eq!(row(&s), (0, 1, "Jednak dziś".into()));
    // Your own words from another device move the row and count for nobody.
    s.incoming(arrival("n2", &person("ja", "Ja", "online"), "Dobrze"));
    assert_eq!(row(&s), (0, 1, "Ty: Dobrze".into()));
}

#[test]
fn an_encrypted_row_reads_from_its_unlock_until_the_keys_go() {
    let mut s = scene(1280, 800);
    let line = |s: &ChatScene| {
        let mut all = s.social.list.conversations.iter();
        s.preview(all.find(|c| c.id == "dm2").unwrap(), false)
    };
    let page = |read: bool| {
        let mut last = list().conversations.remove(1).last_message.unwrap();
        if read {
            (last.decrypted, last.content) = (true, "Klucz pod doniczką".into());
        }
        stellarr_client::social::Page {
            messages: vec![last],
            next_cursor: None,
        }
    };
    s.social_result(View::Conversation(list(), "dm2".into(), page(false)));
    assert_eq!(line(&s), web!("e2ee.preview.sealed"));
    s.social_result(View::Unlocked("dm2".into(), page(true)));
    assert_eq!(line(&s), "Klucz pod doniczką");
    // The server sends every list sealed.
    s.social_result(View::Sync(list()));
    assert_eq!(line(&s), "Klucz pod doniczką");
    s.social_result(View::Changed("dm2".into(), None));
    assert_eq!(line(&s), web!("e2ee.preview.sealed"));
}

#[test]
fn new_conversation_opens_everyone_with_the_search_ready() {
    let mut s = scene(1280, 800);
    s.social.home.tab = Tab::Pending;
    s.social.home.query.insert("x");
    let r = rect(&s, &Button::NewChat);
    click(&mut s, r);
    assert!(s.social.open);
    assert!(s.social.home.tab == Tab::All && s.social.home.query.body == "x");
    s.event(Event::Text("y".into()), 0);
    assert_eq!(
        s.social.home.query.body, "xy",
        "the search has the keyboard"
    );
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
    // Friends are there at once; their news come after.
    assert!(s.social.conversation.is_none());
    assert_eq!(s.take_action(), Some(Action::Social(Op::Refresh)));
    assert!(s.social.home.tab == Tab::All && s.social.home.query.body.is_empty());
}

#[test]
fn lit_tile_goes_to_friends_and_a_server_tile_leaves() {
    let mut s = scene(1280, 800);
    s.social.home.tab = Tab::Blocked;
    let r = rect(&s, &Button::Exit);
    click(&mut s, r);
    assert!(s.social.open, "the conversations tile stays on this side");
    assert!(s.social.home.tab == Tab::Blocked, "on the tab it showed");
    let r = rect(&s, &Button::Server(0));
    click(&mut s, r);
    assert!(!s.social.open, "a server tile goes back to that server");
}

#[test]
fn everything_below_the_header_scrolls_until_the_last_row_shows() {
    let mut s = scene(1280, 354);
    // Find, Friends and the caption scroll with the rows, as on the web,
    // which leaves 12 px under the last of them.
    assert_eq!(s.rail_max_scroll(), 46);
    s.event(Event::Move(150, 200), 0);
    // By the wheel's own distance, cut where the header ends.
    s.event(Event::Scroll(15), 0);
    assert_eq!(rect(&s, &Button::Friends).y, 104 - 15);
    assert_eq!(rect(&s, &Button::Find), Rect::new(76, 52, 223, 29));
    s.event(Event::Scroll(400), 0);
    assert_eq!(s.social.home.rail_scroll, 46);
    let shown = |s: &ChatScene, b: &Button| s.social_buttons().iter().any(|(c, ..)| c == b);
    assert!(!shown(&s, &Button::Find), "the find field scrolled away");
    let last = rect(&s, &Button::Run(Op::Read("dm3".into(), None)));
    assert_eq!(last, Rect::new(76, 174 + 2 * 46 - 46, 223, 44));
    // The keyboard goes on past the edge and brings what it reaches.
    s.event(Event::Key(Key::Escape), 0);
    s.focus_on(Button::Find);
    assert!(s.social.home.focus == Some(Button::Find) && s.social.home.find);
    assert_eq!(rect(&s, &Button::Find), Rect::new(76, 56, 223, 32));
    // A row half under the footer can still be reached by its visible part.
    let mut s = scene(1280, 274);
    let first = rect(&s, &Button::Run(Op::Read("dm1".into(), None)));
    assert_eq!((first.y, first.height), (174, 22));
    click(&mut s, first);
    assert_eq!(
        s.take_action(),
        Some(Action::Social(Op::Read("dm1".into(), None)))
    );
}

#[test]
fn servers_past_the_columns_foot_are_cut_and_the_keyboard_reaches_them() {
    let mut s = scene(1280, 400);
    let before = rect(&s, &Button::Server(0));
    s.shell.servers = (0..9).map(|i| format!("Serwer {i}")).collect();
    // The column's bar moves the tiles, as on the server side.
    let first = rect(&s, &Button::Server(0));
    assert_eq!((first.x, first.y), (before.x - 4, before.y));
    // 249 px of the column show the servers: four tiles and 25 px.
    assert_eq!(rect(&s, &Button::Server(4)).height, 25);
    let shown = |s: &ChatScene, i| {
        let all = s.social_buttons();
        all.iter().any(|(b, ..)| *b == Button::Server(i))
    };
    assert!(!shown(&s, 8));
    s.focus_on(Button::Server(8));
    assert_eq!(rect(&s, &Button::Server(8)).height, 46);
    assert!(!shown(&s, 0));
    let mut surface = Surface::new(1280, 400);
    s.draw(&mut surface);
}

#[test]
fn rows_paint_unread_pill_lock_and_call() {
    let mut s = scene(1280, 800);
    roster(&mut s, "dm3", 1, &["ola"]);
    let mut surface = Surface::new(1280, 800);
    s.draw(&mut surface);
    let px = |x: i32, y: i32| {
        let i = (y as usize * 1280 + x as usize) * 4;
        let p = &surface.pixels()[i..i + 3];
        (p[0], p[1], p[2])
    };
    let brand = (BRAND.r, BRAND.g, BRAND.b);
    let row = |i: i32| 174 + 46 * i;
    // The unread pill ends 8 px inside the row on the second line.
    assert_eq!(px(76 + 231 - 10, row(0) + 31), brand);
    let green = |(r, g, b): (u8, u8, u8)| g > r.saturating_add(60) && g > b.saturating_add(30);
    let phone = (76 + 231 - 22..76 + 231 - 8)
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
            roster(&mut s, "dm3", 1, &["ola"]);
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

#[test]
fn the_open_row_comes_in_as_the_last_one_goes() {
    use stellarr_ui::motion::Reduce;
    let mut s = scene(1280, 800);
    let rows = [
        Button::Friends,
        Button::Run(Op::Read("dm2".into(), None)),
        Button::Run(Op::Read("dm3".into(), None)),
    ]
    .map(|b| rect(&s, &b));
    let mut canvas = Surface::new(1280, 800);
    let mut at = |s: &ChatScene, now| {
        canvas.frame(now, Reduce::Off);
        s.draw(&mut canvas);
        rows.map(|r| {
            let i = ((r.y + 3) * 1280 + r.x + 28) as usize * 4;
            <[u8; 3]>::try_from(&canvas.pixels()[i..i + 3]).unwrap()
        })
    };
    let [open, shut, _] = at(&s, 0);
    assert_ne!(open, shut);
    for (now, id, from, to) in [
        (1000, "dm2", [open, shut, shut], [shut, open, shut]),
        (2000, "dm3", [shut, open, shut], [shut, shut, open]),
    ] {
        let page = Page {
            messages: vec![],
            next_cursor: None,
        };
        s.social.conversation = Some((id.into(), page));
        assert_eq!(at(&s, now), from);
        let half = at(&s, now + 30);
        for i in 0..3 {
            let moves = from[i] != to[i];
            assert_eq!(moves, ![open, shut].contains(&half[i]), "{id} {i}");
        }
        assert_eq!(at(&s, now + 90), to);
    }
}

/// In the voice fixture's first room, then on this side.
fn in_call(w: u32, h: u32) -> ChatScene {
    let mut s = ChatScene::connected(
        w,
        h,
        "Klub".into(),
        "Ja".into(),
        vec!["ogólny".into(), "podróże".into()],
    );
    s.me_id("ja".into());
    s.voice = Some(stellarr_client::voice::fixture());
    s.activate(Control::Voice(0));
    s.voice_update(stellarr_client::voice::Update::Connected(1));
    s.open_social();
    s.take_action();
    s.social_result(View::List(list()));
    s
}
/// A control of the shared footer, where this rail has it.
fn footer(s: &ChatScene, c: Control) -> Option<Rect> {
    s.social_buttons()
        .into_iter()
        .find(|(b, ..)| *b == Button::Footer(c))
        .map(|(_, r, _)| r)
}
fn press(s: &mut ChatScene, c: Control) {
    let r = footer(s, c).unwrap_or_else(|| panic!("{c:?} is in the footer"));
    click(s, r);
}
fn call(s: &ChatScene) -> &stellarr_client::voice::Controller {
    s.voice.as_ref().unwrap()
}
/// Draws the scene, and with STELLARR_ACTIVITY_PPM set writes it there.
fn shot(s: &ChatScene, name: &str) {
    let (w, h) = (s.geometry.w, s.geometry.h);
    let mut surface = Surface::new(w, h);
    s.draw(&mut surface);
    if let Some(dir) = std::env::var_os("STELLARR_ACTIVITY_PPM") {
        let mut out = format!("P6\n{w} {h}\n255\n").into_bytes();
        for px in surface.pixels().as_chunks::<4>().0 {
            out.extend_from_slice(&px[..3])
        }
        std::fs::write(std::path::Path::new(&dir).join(format!("{name}.ppm")), out).unwrap();
    }
}
/// What stands over the account row while something runs.
fn running(c: Control) -> bool {
    matches!(
        c,
        Control::RailActivity | Control::RailActivityClose | Control::Call(_)
    )
}
/// The footer as a screen reader has it, name and description, in order.
fn read_footer(s: &ChatScene, dm: bool) -> Vec<(String, Option<String>)> {
    use crate::accessibility::{Snapshot, Target};
    let buttons = s.social_buttons();
    Snapshot::new(1., None, Some(s))
        .items
        .into_iter()
        .filter(|i| match i.target() {
            Target::Social(k) if dm => matches!(&buttons[*k].0, Button::Footer(c) if running(*c)),
            Target::Shell(c) if !dm => running(*c),
            _ => false,
        })
        .map(|i| {
            (
                i.node.label().unwrap_or_default().to_owned(),
                i.node.description().map(str::to_owned),
            )
        })
        .collect()
}

#[test]
fn the_dock_and_your_activity_stand_over_the_rails_own_footer() {
    let mut s = scene(1280, 800);
    let view = s.rail_view();
    // Nothing runs: the list reaches the rail's own footer row.
    assert_eq!(view.y + view.height as i32, 800 - 78);
    assert!(
        !s.social_buttons()
            .iter()
            .any(|(b, ..)| matches!(b, Button::Footer(c) if running(*c)))
    );
    // Your own activity: its row and its cross over the footer row, and
    // the list gives up the row's height.
    let _rx = s.run_own_activity("Orbita");
    assert!(s.social.open);
    assert_eq!(s.rail_view().height, view.height - 47);
    let row = footer(&s, Control::RailActivity).unwrap();
    let cross = footer(&s, Control::RailActivityClose).unwrap();
    let end = |r: Rect| r.y + r.height as i32;
    assert!(row.y > end(s.rail_view()) && end(row) <= 800 - 78);
    assert!(cross.x >= row.x + row.width as i32 && row.intersection(cross).is_none());
    // The call's dock under it, over the account row.
    s.voice = Some(stellarr_client::voice::fixture());
    s.activate(Control::Voice(0));
    s.voice_update(stellarr_client::voice::Update::Connected(1));
    // Joining leads to the call's room on the server side.
    assert!(!s.social.open);
    s.activate(Control::Social);
    s.take_action();
    s.social_result(View::List(list()));
    assert_eq!(s.rail_view().height, view.height - 47 - 97);
    let row = footer(&s, Control::RailActivity).unwrap();
    let hang = footer(&s, Control::Call(Call::Hang)).unwrap();
    assert!(row.y > end(s.rail_view()) && end(row) <= hang.y);
    assert!(end(hang) <= footer(&s, Control::AccountMenu).unwrap().y);
    // Each ends, and the list has its height back.
    press(&mut s, Control::Call(Call::Hang));
    assert_eq!(s.rail_view().height, view.height - 47);
    press(&mut s, Control::RailActivityClose);
    assert_eq!(s.rail_view(), view);
    assert!(
        !s.social_buttons()
            .iter()
            .any(|(b, ..)| matches!(b, Button::Footer(c) if running(*c)))
    );
}

#[test]
fn a_scrolled_list_comes_back_when_the_footer_goes() {
    let mut s = in_call(1280, 400);
    let _rx = s.run_own_activity("Orbita");
    let most = s.rail_max_scroll();
    assert!(most > 0, "the footer leaves the rows less room");
    s.event(Event::Move(150, 120), 0);
    s.event(Event::Scroll(1000), 0);
    assert_eq!(s.social.home.rail_scroll, most);
    press(&mut s, Control::Call(Call::Hang));
    press(&mut s, Control::RailActivityClose);
    assert_eq!(s.rail_max_scroll(), 0);
    assert_eq!(
        rect(&s, &Button::Find).y,
        FIND_Y,
        "the list is back at its top"
    );
}

#[test]
fn every_dock_control_works_from_the_messages_rail() {
    let mut s = in_call(1280, 800);
    for muted in [true, false] {
        press(&mut s, Control::Call(Call::Mic));
        assert_eq!(call(&s).muted, muted);
    }
    press(&mut s, Control::Call(Call::Sound));
    assert!(call(&s).deaf && !call(&s).muted);
    press(&mut s, Control::Call(Call::Sound));
    assert!(!call(&s).deaf);
    // The camera is on at once, wherever its button is pressed.
    for on in [true, false] {
        press(&mut s, Control::Call(Call::Camera));
        assert!(s.social.open && call(&s).camera() == on);
    }
    // The screen keeps its question on the call's stage, which is in the
    // server's room.
    let back = |s: &mut ChatScene| {
        s.leave_call_view();
        assert!(!s.shell.media_open && call(s).source().is_none());
        s.activate(Control::Social);
        s.take_action();
        s.social_result(View::List(list()));
        assert!(s.social.open);
    };
    press(&mut s, Control::Call(Call::Screen));
    assert!(s.shell.share_warning && !s.social.open && call(&s).source().is_none());
    s.event(Event::Key(Key::Escape), 0);
    assert!(s.stage_panel());
    back(&mut s);
    // The line leads back to your screen in the call, and is words without.
    let share = |s: &mut ChatScene, source| s.voice.as_mut().unwrap().capture(source);
    assert!(footer(&s, Control::Call(Call::Status)).is_none());
    share(&mut s, Some(stellarr_client::voice::Source::Screen));
    press(&mut s, Control::Call(Call::Status));
    assert!(s.stage_panel() && !s.social.open);
    share(&mut s, None);
    back(&mut s);
    // The caret's panel opens over the rail, its rows answer, and it
    // closes as it opened.
    let caret = s
        .social_buttons()
        .into_iter()
        .find(|(b, ..)| matches!(b, Button::Footer(Control::Call(Call::Menu(_)))))
        .unwrap();
    click(&mut s, caret.1);
    assert!(s.shell.pop.menu.is_some());
    let (id, pick) = s
        .social_buttons()
        .into_iter()
        .filter_map(|(b, r, _)| match b {
            Button::Footer(Control::Call(Call::Pick(id))) => Some((id, r)),
            _ => None,
        })
        .next_back()
        .expect("the panel's rows take the pointer first");
    // As `menus::pick` reads a row's id: the setting, then its value.
    let (setting, value) = ([3, 4, 11, 16, 17][(id / 10).min(4) as usize], id % 10);
    click(&mut s, pick);
    assert!(s.shell.pop.menu.is_some(), "a pick keeps the panel open");
    assert_eq!(call(&s).choice(setting), value);
    click(&mut s, caret.1);
    assert!(s.shell.pop.menu.is_none());
    // Its way to the sound settings opens them over this side, and
    // Escape brings this side back.
    click(&mut s, caret.1);
    press(&mut s, Control::Call(Call::Footer));
    assert!(s.shell.pop.menu.is_none() && s.appearance.open);
    s.draw(&mut Surface::recorder(1280, 800));
    s.event(Event::Key(Key::Escape), 0);
    assert!(s.social.open && !s.appearance.open && !s.shell.media_open);
    // The soundboard hangs over the dock and closes on Escape.
    press(&mut s, Control::Call(Call::Board));
    assert!(s.board_open());
    shot(&s, "dm-footer-board-1280");
    s.event(Event::Key(Key::Escape), 0);
    assert!(!s.board_open() && s.social.open);
    // Leaving works while the side waits on the server, as the strip did.
    s.social.pending = true;
    press(&mut s, Control::Call(Call::Hang));
    assert!(call(&s).current.is_none());
    assert!(s.social.open);
}

#[test]
fn the_soundboard_goes_with_the_rail_under_it() {
    let mut s = in_call(1280, 800);
    press(&mut s, Control::Call(Call::Board));
    let (panel, dock) = (s.board_panel().unwrap(), s.footer_top());
    assert_eq!(panel.y + panel.height as i32, dock + 7);
    // Too narrow for the rail, and its button goes with it.
    s.resize(680, 720);
    s.tick(10);
    assert!(s.shell.pop.menu.is_none() && s.social.open);
}

#[test]
fn a_failed_call_keeps_its_line_in_the_rail() {
    let mut s = in_call(1280, 800);
    s.voice_update(stellarr_client::voice::Update::Failed(
        1,
        "Połączenie głosowe zostało zakończone.",
    ));
    assert!(call(&s).current.is_none() && s.dock_height() > 0);
    assert!(footer(&s, Control::Call(Call::Status)).is_none());
    let words = s.call_words().unwrap();
    assert!(words.ends_with(web!("shell.voiceFailed")), "{words}");
    let tree = crate::accessibility::Snapshot::new(1., None, Some(&s));
    let line = (tree.items.iter())
        .find(|item| item.node.value() == Some(&*words) && item.node.bounds().is_some());
    assert!(line.is_some(), "a reader finds it in its place");
    press(&mut s, Control::Call(Call::Hang));
    assert!(s.social.open && s.dock_height() == 0);
}

#[test]
fn a_private_call_has_its_dock_here_without_a_soundboard() {
    let mut s = scene(1280, 800);
    s.voice = Some(stellarr_client::voice::fixture());
    s.voice
        .as_mut()
        .unwrap()
        .call("dm1", "Maja Nowak", "maja", false);
    s.voice_update(stellarr_client::voice::Update::Connected(1));
    assert_eq!(call(&s).direct(), Some("dm1"));
    assert!(footer(&s, Control::Call(Call::Hang)).is_some());
    assert!(footer(&s, Control::Call(Call::Board)).is_none());
    press(&mut s, Control::Call(Call::Mic));
    assert!(call(&s).muted);
    press(&mut s, Control::Call(Call::Mic));
    shot(&s, "dm-footer-direct-1280");
    press(&mut s, Control::Call(Call::Hang));
    assert!(call(&s).current.is_none() && s.dock_height() == 0);
}

#[test]
fn your_activity_row_shows_and_hides_its_window_here() {
    let mut s = scene(1280, 800);
    let _rx = s.run_own_activity("Orbita");
    // The window floats over this side too, and the row says so.
    assert!(matches!(s.activity_layer(), ActivityLayer::Beside));
    let words = read_footer(&s, true);
    assert_eq!(
        words[0],
        ("Orbita, W oknie".into(), Some("Zminimalizuj Orbita".into()))
    );
    assert_eq!(words[1], ("Zamknij Orbita".into(), None));
    shot(&s, "dm-footer-activity-1280");
    // It answers while this side waits on the server.
    s.social.pending = true;
    let row = footer(&s, Control::RailActivity).unwrap();
    click(&mut s, row);
    assert!(s.social.open && s.activity_layer() == ActivityLayer::Off);
    s.social.pending = false;
    assert_eq!(
        read_footer(&s, true)[0],
        ("Orbita, W tle".into(), Some("Wróć do Orbita".into()))
    );
    s.social.home.focus = Some(Button::Footer(Control::RailActivity));
    s.event(Event::Key(Key::Enter), 0);
    assert!(s.social.open);
    assert!(matches!(s.activity_layer(), ActivityLayer::Beside));
}

#[test]
fn the_footer_reads_as_on_the_server_rail() {
    let mut s = ChatScene::connected(
        1280,
        800,
        "Klub".into(),
        "Ja".into(),
        vec!["ogólny".into(), "podróże".into()],
    );
    s.me_id("ja".into());
    s.voice = Some(stellarr_client::voice::fixture());
    s.activate(Control::Voice(0));
    s.voice_update(stellarr_client::voice::Update::Connected(1));
    // Beside the call's own room the dock would be its line alone.
    s.leave_call_view();
    let _rx = s.run_own_activity("Orbita");
    // In the background, where both rails word the row alike.
    s.activate(Control::RailActivity);
    let server = read_footer(&s, false);
    s.open_social();
    s.take_action();
    s.social_result(View::List(list()));
    assert_eq!(read_footer(&s, true), server);
    // The activity's row and its cross, the way out of the call and six more;
    // the call's line leads nowhere from its own room.
    assert!(server.len() >= 9, "{server:?}");
}

#[test]
#[ignore = "writes the messages rail's footer to STELLARR_ACTIVITY_PPM"]
fn dm_footer_preview() {
    for w in [1280, 680] {
        let h = if w < 768 { 720 } else { 800 };
        // A call in a server's channel, the drawer open where it is one.
        let mut s = in_call(w, h);
        s.call_tick(0);
        s.call_tick(83_000);
        if s.side_width() == 0 {
            s.social.home.drawer = true;
        }
        shot(&s, &format!("dm-footer-call-{w}"));
        // Your own activity over it.
        let _rx = s.run_own_activity("Orbita");
        shot(&s, &format!("dm-footer-both-{w}"));
        // Your own activity alone.
        let mut s = scene(w, h);
        let _rx = s.run_own_activity("Orbita");
        if s.side_width() == 0 {
            s.social.home.drawer = true;
        }
        let row = footer(&s, Control::RailActivity).unwrap();
        s.event(Event::Move(row.x + 4, row.y + 4), 0);
        s.tick(100);
        s.tick(300);
        shot(&s, &format!("dm-footer-activity-{w}"));
    }
}

#[test]
fn the_drawer_slides_both_ways_and_then_rests() {
    use stellarr_ui::motion::Reduce;
    let mut s = scene(420, 700);
    let mut surface = Surface::recorder(420, 700);
    let mut frame = |s: &ChatScene, now| {
        surface.frame(now, Reduce::Off);
        surface.reset();
        s.draw(&mut surface);
        (surface.layers().len(), surface.next_frame() == Some(now))
    };
    // Until it is wanted there is nothing to draw but the page.
    assert_eq!(frame(&s, 0), (0, false));
    s.navigate(&Button::Drawer);
    assert_eq!(frame(&s, 1000), (0, true));
    // The servers and the rail travel apart, each its own way.
    assert_eq!(frame(&s, 1070), (2, true));
    assert_eq!(frame(&s, 1140), (0, false));
    // Closed at once for the pointer and the keyboard, it leaves as it came.
    s.dm_drawer(false);
    assert!(!s.dm_rail_shown());
    assert_eq!(frame(&s, 2000), (0, true));
    assert_eq!(frame(&s, 2070), (2, true));
    assert_eq!(frame(&s, 2140), (0, false));
}

#[test]
fn the_launcher_opens_its_dialogs_over_this_side() {
    use crate::chat_ops::sheet::Scope;
    let mut s = scene(1280, 800);
    s.servers((0..14).map(|i| format!("S{i}")).collect(), 0);
    let tile = footer(&s, Control::Directory).unwrap();
    assert_eq!(tile, Rect::new(11, 738, 46, 46), "the server side's place");
    for (k, scope) in [
        (0, Some(Scope::NewServer)),
        (1, Some(Scope::Discover)),
        (2, None),
    ] {
        s.event(Event::Move(tile.x + 20, tile.y + 20), 0);
        s.tick(0);
        // The open items lie over the servers' tiles.
        let item = footer(&s, Control::Launch(k)).unwrap();
        let (x, y) = (item.x + 20, item.y + 20);
        assert_eq!(item.y, 738 - 52 * (i32::from(k) + 1));
        s.event(Event::Move(x, y), 0);
        shot(&s, &format!("dm-launcher-{k}"));
        s.event(Event::Down, 0);
        s.event(Event::Up, 0);
        assert!(s.social.open && !s.launcher_open());
        assert_eq!(s.sheet_target().map(|t| t.0), scope);
        // Each is all there is until Escape puts it away.
        shot(&s, &format!("dm-launcher-{k}-open"));
        let alone = matches!(s.activity_layer(), ActivityLayer::Alone);
        assert!(s.server_sheet_in_front() || alone);
        s.take_action();
        s.event(Event::Key(Key::Escape), 0);
        assert!(!s.server_sheet_in_front() && s.social.open);
        assert!(!matches!(s.activity_layer(), ActivityLayer::Alone));
        s.event(Event::Move(700, 400), 0);
        s.tick(0);
    }
}

#[test]
fn the_launchers_items_throw_their_shadow_on_its_tile() {
    let mut s = scene(1280, 800);
    let tile = footer(&s, Control::Directory).unwrap();
    let face = |s: &ChatScene| {
        let mut surface = Surface::new(1280, 800);
        s.draw(&mut surface);
        let pixels = surface.pixels().as_chunks::<4>().0.to_vec();
        [4, 42].map(|y| pixels[((tile.y + y) * 1280 + tile.x + 23) as usize])
    };
    let [top, foot] = face(&s);
    assert_eq!(top, foot);
    s.event(Event::Move(tile.x + 20, tile.y + 20), 0);
    // They rise and fade in from the moment the launcher opens.
    s.tick(0);
    s.tick(1000);
    let [top, foot] = face(&s);
    assert!((0..3).all(|i| top[i] < foot[i]), "{top:?} {foot:?}");
}

#[test]
fn the_keyboard_opens_the_launcher_and_escape_returns_to_its_tile() {
    let mut s = scene(1280, 800);
    s.focus_on(Button::Footer(Control::Directory));
    s.tick(0);
    assert!(s.launcher_open());
    s.focus_on(Button::Footer(Control::Launch(2)));
    s.tick(0);
    assert!(s.launcher_open());
    s.event(Event::Key(Key::Escape), 0);
    s.tick(0);
    assert!(!s.launcher_open() && s.social.open);
    assert!(s.social.home.focus == Some(Button::Footer(Control::Directory)));
}

#[test]
fn a_sealed_newest_message_is_said_once_it_can_be_read() {
    let mut s = scene(1280, 800);
    let list = &mut s.social.list.conversations;
    list.retain(|c| (c.last_message.as_ref()).is_some_and(|m| m.encrypted.is_some()));
    list.truncate(1);
    let sealed = list[0].last_message.clone().unwrap();
    let id = list[0].id.clone();
    let said = |s: &ChatScene| s.preview(&s.social.list.conversations[0], false);
    assert_eq!(said(&s), web!("e2ee.preview.sealed"));
    let read = |message: &str| {
        let mut read = sealed.clone();
        read.id = message.into();
        read.channel_id = id.clone();
        read.content = "Do jutra".into();
        read.decrypted = true;
        View::Newest(read)
    };
    // An older one: what came since is still sealed.
    s.social_result(read("older"));
    assert_eq!(said(&s), web!("e2ee.preview.sealed"));
    s.social_result(read(&sealed.id));
    assert_eq!(said(&s), "Do jutra");
}

#[test]
fn a_reader_gets_to_the_conversations_scrolled_out_of_view() {
    use crate::accessibility::{Target, read_through};
    let mut s = scene(1280, 500);
    let mut all = list();
    all.conversations = (0..30)
        .map(|i| {
            let mut c = list().conversations.remove(0);
            c.id = format!("dm{i:02}");
            c.peer = person(&format!("o{i:02}"), &format!("Osoba {i:02}"), "online");
            c
        })
        .collect();
    s.social_result(View::Sync(all));
    for back in [false, true] {
        s.social.home.focus = None;
        let names = read_through(&mut s, back, |t| matches!(t, Target::Social(_)));
        let has = |i: usize| {
            let own = format!("Osoba {i:02}");
            names.iter().any(|n| n.contains(&own))
        };
        assert!((0..30).all(has), "{names:?}");
    }
}
