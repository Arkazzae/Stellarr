use super::*;
use crate::social::tests::{chat, click, friends, page, person};
use stellarr_client::social::{Encryption, State};

fn at(scene: &ChatScene, pick: impl Fn(&Button) -> bool) -> Option<Rect> {
    scene
        .social_buttons()
        .into_iter()
        .find(|(b, ..)| pick(b))
        .map(|(_, r, _)| r)
}
fn press(scene: &mut ChatScene, pick: impl Fn(&Button) -> bool) {
    let r = at(scene, pick).expect("control on screen");
    click(scene, r);
}
fn home(w: u32, h: u32) -> ChatScene {
    let mut scene = chat();
    scene.resize(w, h);
    scene.open_social();
    scene.take_action();
    scene.social_result(View::List(friends()));
    scene
}
fn plain(mut list: State) -> State {
    list.conversations[0].encryption = Some(Encryption {
        state: "off".into(),
        requested_by_id: None,
        enabled_at: None,
        current_epoch_id: None,
    });
    list
}
fn paint(scene: &ChatScene) {
    let mut s = Surface::new(scene.geometry.w, scene.geometry.h);
    scene.draw(&mut s);
}

#[test]
fn tabs_select_with_arrows_and_stay_in_view_at_every_width() {
    for (w, h) in [(320, 600), (680, 600), (1280, 720), (1440, 900)] {
        let mut scene = home(w, h);
        for tab in TABS {
            assert!(at(&scene, |b| *b == Button::Tab(tab)).is_some() || w < 768);
        }
        assert!(at(&scene, |b| *b == Button::Tab(Tab::Add)).is_some());
        for _ in 0..60 {
            if scene.social.home.focus == Some(Button::Tab(Tab::Online)) {
                break;
            }
            scene.event(Event::Tab { reverse: false }, 0);
        }
        assert!(scene.social.home.focus == Some(Button::Tab(Tab::Online)));
        for (key, tab) in [
            (Key::Right, Tab::All),
            (Key::End, Tab::Blocked),
            (Key::Right, Tab::Online),
            (Key::Left, Tab::Blocked),
            (Key::Home, Tab::Online),
            (Key::Left, Tab::Blocked),
        ] {
            scene.event(Event::Key(key), 0);
            assert!(scene.social.home.tab == tab);
            let r = at(&scene, |b| *b == Button::Tab(tab)).unwrap();
            assert_eq!(r.width as i32, scene.tab_width(tab), "{w}: whole tab shown");
            assert!(r.x >= scene.room_span().0 && r.x + (r.width as i32) <= w as i32);
            paint(&scene);
        }
        assert!(scene.take_action().is_none());
    }
}

#[test]
fn rows_show_the_actions_web_offers_for_each_list() {
    let mut scene = home(1280, 720);
    let has = |s: &ChatScene, b: Button| at(s, |c| *c == b).is_some();
    assert!(has(&scene, Button::Menu("leon".into())));
    assert!(has(&scene, Button::CallPerson("leon".into())));
    assert!(has(&scene, Button::Run(Op::Open("leon".into()))));
    assert!(has(&scene, Button::Profile("leon".into())));
    press(&mut scene, |b| *b == Button::Tab(Tab::Pending));
    assert!(has(&scene, Button::Run(Op::Accept("pending".into()))));
    assert!(has(&scene, Button::Run(Op::Dismiss("pending".into()))));
    let mut list = friends();
    list.requests[0].direction = "outgoing".into();
    list.blocked.push(person("zenon"));
    scene.social_result(View::Sync(list));
    assert!(has(&scene, Button::Run(Op::Dismiss("pending".into()))));
    assert!(!has(&scene, Button::Run(Op::Accept("pending".into()))));
    paint(&scene);
    press(&mut scene, |b| *b == Button::Tab(Tab::Blocked));
    assert!(has(&scene, Button::Run(Op::Unblock("zenon".into()))));
    assert!(!has(&scene, Button::Run(Op::Open("zenon".into()))));
    paint(&scene);
    // A phone keeps the call in the row menu.
    let mut phone = home(390, 844);
    assert!(!has(&phone, Button::CallPerson("adam".into())));
    press(&mut phone, |b| *b == Button::Menu("adam".into()));
    assert!(has(&phone, Button::CallPerson("adam".into())));
    paint(&phone);
}

#[test]
fn search_narrows_lists_but_not_requests_and_offers_a_way_back() {
    let mut scene = home(960, 640);
    scene.event(Event::Text("zzz".into()), 0);
    assert!(scene.social.people().is_empty());
    paint(&scene);
    press(&mut scene, |b| *b == Button::ClearSearch);
    assert_eq!(scene.social.people().len(), 7);
    scene.event(Event::Key(Key::Enter), 0);
    assert!(scene.take_action().is_none(), "a bare Enter opens no one");
    press(&mut scene, |b| *b == Button::Tab(Tab::Pending));
    scene.event(Event::Text("zzz".into()), 0);
    assert_eq!(scene.social.people().len(), 1);
    scene.event(Event::Key(Key::Enter), 0);
    assert!(scene.take_action().is_none());
    let mut empty = home(960, 640);
    empty.social_result(View::List(State::default()));
    press(&mut empty, |b| *b == Button::Invite);
    assert!(empty.social.home.tab == Tab::Add);
    paint(&empty);
}

#[test]
fn add_friend_keeps_the_form_and_explains_each_answer() {
    use stellarr_client::social::Invite;
    let mut scene = home(960, 640);
    press(&mut scene, |b| *b == Button::Tab(Tab::Add));
    assert!(at(&scene, |b| *b == Button::Input).is_some());
    scene.event(Event::Key(Key::Enter), 0);
    assert!(scene.take_action().is_none(), "an empty name sends nothing");
    scene.event(Event::Text("@nowy".into()), 0);
    assert!(scene.social.field.body.is_empty() && scene.social.home.query.body.is_empty());
    scene.event(Event::Key(Key::Enter), 0);
    assert_eq!(
        scene.take_action(),
        Some(Action::Social(Op::Invite("nowy".into())))
    );
    scene.social_result(View::Invited("nowy".into(), Invite::Unknown, friends()));
    assert!(scene.social.home.tab == Tab::Add);
    assert_eq!(scene.social.friends.add.body, "@nowy");
    assert!(invite_text(Invite::Unknown, "nowy").contains("@nowy"));
    paint(&scene);
    scene.event(Event::Text("a".into()), 0);
    assert!(
        scene.social.friends.answer.is_none(),
        "typing clears the answer"
    );
    scene.event(Event::Key(Key::Enter), 0);
    assert_eq!(
        scene.take_action(),
        Some(Action::Social(Op::Invite("nowya".into())))
    );
    let mut list = friends();
    list.requests[0].direction = "outgoing".into();
    scene.social_result(View::Invited("nowya".into(), Invite::Sent, list));
    assert!(scene.social.home.tab == Tab::Add);
    assert!(scene.social.friends.add.body.is_empty());
    assert_eq!(
        scene.social.friends.answer,
        Some((Invite::Sent, "nowya".into()))
    );
    paint(&scene);
    // A later refresh keeps the user on the form.
    scene.social_result(View::List(friends()));
    assert!(scene.social.home.tab == Tab::Add);
}

#[test]
fn remove_and_block_wait_for_the_confirmation_card() {
    for (w, h) in [(320, 600), (1280, 720)] {
        let mut scene = home(w, h);
        let first = scene.social.people()[0].user.id.clone();
        press(&mut scene, |b| *b == Button::Menu(first.clone()));
        assert_eq!(scene.social.friends.menu.as_deref(), Some(first.as_str()));
        paint(&scene);
        press(&mut scene, |b| *b == Button::Ask(Op::Remove(first.clone())));
        assert!(scene.social.friends.menu.is_none());
        assert!(scene.take_action().is_none());
        paint(&scene);
        // Typing and Enter do not reach the list behind the card.
        scene.event(Event::Text("x".into()), 0);
        assert!(scene.social.home.query.body.is_empty());
        press(&mut scene, |b| *b == Button::Dismiss);
        assert!(scene.social.friends.ask.is_none() && scene.take_action().is_none());
        press(&mut scene, |b| *b == Button::Menu(first.clone()));
        scene.event(Event::Key(Key::Escape), 0);
        assert!(scene.social.friends.menu.is_none() && scene.social.open);
        press(&mut scene, |b| *b == Button::Menu(first.clone()));
        press(&mut scene, |b| *b == Button::Ask(Op::Block(first.clone())));
        press(&mut scene, |b| *b == Button::Agree);
        assert_eq!(
            scene.take_action(),
            Some(Action::Social(Op::Block(first.clone())))
        );
        // The person leaves the list while a question about them is open.
        scene.social_result(View::List(friends()));
        press(&mut scene, |b| *b == Button::Menu(first.clone()));
        press(&mut scene, |b| *b == Button::Ask(Op::Remove(first.clone())));
        let mut list = friends();
        list.friends.retain(|f| f.user.id != first);
        scene.social_result(View::Sync(list));
        assert!(scene.social.friends.ask.is_none());
        scene.event(Event::Key(Key::Enter), 0);
        assert!(scene.take_action().is_none());
    }
}

#[test]
fn request_withdrawn_while_its_row_is_focused_does_nothing() {
    let mut scene = home(960, 640);
    press(&mut scene, |b| *b == Button::Tab(Tab::Pending));
    let accept = Button::Run(Op::Accept("pending".into()));
    for _ in 0..60 {
        if scene.social.home.focus.as_ref() == Some(&accept) {
            break;
        }
        scene.event(Event::Tab { reverse: false }, 0);
    }
    assert!(scene.social.home.focus.as_ref() == Some(&accept));
    let mut list = friends();
    list.requests.clear();
    scene.social_result(View::Sync(list));
    assert!(scene.social.home.focus.is_none());
    assert_eq!(scene.social.badge(), 0);
    scene.event(Event::Key(Key::Enter), 0);
    assert!(scene.take_action().is_none());
    paint(&scene);
    // A new request shows up live with its count.
    scene.social_result(View::Sync(friends()));
    assert_eq!(scene.social.badge(), 1);
    assert!(at(&scene, |b| *b == accept).is_some());
}

#[test]
fn block_arriving_while_the_dm_is_open_returns_to_friends() {
    for w in [680, 1280, 1440] {
        let mut scene = chat();
        scene.resize(w, 720);
        scene.open_social();
        scene.take_action();
        scene.social_result(View::Conversation(friends(), "dm".into(), page(false)));
        assert_eq!(
            scene.take_action(),
            Some(Action::Social(Op::Verification("maja".into())))
        );
        scene.event(Event::Text("sekret".into()), 0);
        scene.social.home.profile = Some("maja".into());
        let mut list = friends();
        list.conversations.retain(|c| c.id != "dm");
        let maja = list.friends.remove(0).user;
        list.blocked.push(maja);
        scene.social_result(View::Sync(list));
        assert!(scene.social.conversation.is_none());
        assert!(scene.social.field.body.is_empty());
        assert!(scene.social.home.profile.is_none() && scene.social.home.focus.is_none());
        assert!(!scene.overlay_open());
        scene.event(Event::Key(Key::Enter), 0);
        assert!(scene.take_action().is_none());
        assert!(
            at(
                &scene,
                |b| matches!(b, Button::Run(Op::Open(id)) if id == "maja")
            )
            .is_none()
        );
        paint(&scene);
    }
}

#[test]
fn people_in_the_lists_open_their_card_beside_the_row() {
    let wide = home(1280, 720);
    assert_eq!(wide.profile_width(), panel::COLUMN);
    let column = |pick: Button| {
        wide.social_buttons()
            .into_iter()
            .find(|(b, r, _)| *b == pick && r.x >= 1280 - panel::COLUMN)
            .map(|(_, r, _)| r)
    };
    let active = column(Button::Profile("maja".into())).expect("maja is listed as active");
    assert!(column(Button::Run(Op::Open("maja".into()))).is_some());
    paint(&wide);
    // The card hangs off the copy that was pressed: the one in the
    // activity column opens to its left.
    let mut scene = home(1280, 720);
    click(&mut scene, active);
    assert_eq!(
        scene.take_action(),
        Some(Action::Social(Op::Profile("maja".into(), None)))
    );
    let (x, _) = scene
        .profile_ime()
        .expect("the card offers a message field");
    assert!(x < active.x && x > active.x - 340);
    assert!(!scene.floating() && scene.social.home.profile.is_none());
    paint(&scene);
    for w in [390, 1100] {
        let mut scene = home(w, 720);
        assert_eq!(scene.profile_width(), 0);
        let id = scene.social.people()[0].user.id.clone();
        press(&mut scene, |b| *b == Button::Profile(id.clone()));
        assert!(scene.shell.card.is_some() && !scene.floating());
        paint(&scene);
        // Escape puts the card away and leaves Friends open.
        scene.event(Event::Key(Key::Escape), 0);
        assert!(scene.shell.card.is_none() && scene.social.open);
    }
    // Requests and blocked people open the same card.
    let mut scene = home(1280, 720);
    let mut list = friends();
    list.blocked.push(person("ola"));
    scene.social_result(View::List(list));
    scene.social.home.tab = Tab::Blocked;
    press(&mut scene, |b| *b == Button::Profile("ola".into()));
    assert!(scene.shell.card.is_some());
    // The card has no message field for someone blocked.
    assert!(scene.profile_ime().is_none());
}

#[test]
fn dm_profile_track_opens_by_default_from_1440_and_toggles_from_1024() {
    for (w, open) in [(1440, true), (1280, false), (1024, false)] {
        let mut scene = chat();
        scene.resize(w, 800);
        scene.open_social();
        scene.take_action();
        scene.social_result(View::Conversation(friends(), "dm".into(), page(false)));
        assert_eq!(scene.profile_width() > 0, open, "{w}");
        press(&mut scene, |b| *b == Button::Profile("maja".into()));
        assert_eq!(scene.profile_width() > 0, !open, "{w}");
        assert!(!scene.floating());
        paint(&scene);
    }
    let mut narrow = chat();
    narrow.resize(680, 800);
    narrow.open_social();
    narrow.take_action();
    narrow.social_result(View::Conversation(friends(), "dm".into(), page(false)));
    press(&mut narrow, |b| *b == Button::Profile("maja".into()));
    assert!(narrow.floating() && narrow.profile_width() == 0);
    paint(&narrow);
}

#[test]
fn calling_a_friend_opens_the_chat_and_rings_only_when_allowed() {
    let mut scene = home(1280, 720);
    scene.voice = Some(stellarr_client::voice::fixture());
    press(&mut scene, |b| *b == Button::CallPerson("maja".into()));
    assert_eq!(
        scene.take_action(),
        Some(Action::Social(Op::Open("maja".into())))
    );
    scene.social_result(View::Conversation(
        plain(friends()),
        "dm".into(),
        page(false),
    ));
    assert_eq!(scene.voice.as_ref().unwrap().direct(), Some("dm"));
    // A locked encrypted chat never starts a call on its own.
    let mut locked = home(1280, 720);
    locked.voice = Some(stellarr_client::voice::fixture());
    press(&mut locked, |b| *b == Button::CallPerson("maja".into()));
    locked.take_action();
    locked.social_result(View::Conversation(friends(), "dm".into(), page(false)));
    assert!(locked.voice.as_ref().unwrap().direct().is_none());
    locked.social_result(View::Unlocked("dm".into(), page(true)));
    assert!(locked.voice.as_ref().unwrap().direct().is_none());
}

fn dm(w: u32, h: u32, list: State) -> ChatScene {
    let mut scene = chat();
    scene.resize(w, h);
    scene.voice = Some(stellarr_client::voice::fixture());
    scene.open_social();
    scene.take_action();
    scene.social_result(View::Conversation(list, "dm".into(), page(false)));
    // A locked chat looks up what this device keeps about its code.
    scene.take_action();
    scene
}
fn has(scene: &ChatScene, pick: impl Fn(&Button) -> bool) -> bool {
    at(scene, pick).is_some()
}
fn with(state: &str, by: Option<&str>, since: Option<&str>) -> State {
    let mut list = friends();
    list.conversations[0].encryption = Some(Encryption {
        state: state.into(),
        requested_by_id: by.map(Into::into),
        enabled_at: since.map(Into::into),
        current_epoch_id: since.map(|_| "epoch".into()),
    });
    list
}

#[test]
fn dm_header_carries_face_call_and_profile_and_the_profile_carries_encryption() {
    let mut scene = dm(1280, 720, friends());
    let head: Vec<_> = scene
        .social_buttons()
        .into_iter()
        .filter(|(_, r, _)| r.y < room::HEAD && r.x >= scene.side_width())
        .map(|(b, ..)| b)
        .collect();
    assert!(head.contains(&Button::Who) && head.contains(&Button::Profile("maja".into())));
    assert!(
        !head
            .iter()
            .any(|b| matches!(b, Button::Back | Button::Refresh))
    );
    assert!(
        !head.contains(&Button::Call),
        "a locked chat offers no call"
    );
    assert!(!has(&scene, |b| *b == Button::Disable));
    // The rail keeps its home tile beside the header.
    let mut s = Surface::new(1280, 720);
    scene.draw(&mut s);
    let px = |x: usize, y: usize| s.pixels()[(y * 1280 + x) * 4..][..3].to_vec();
    assert_ne!(px(14, 32), px(14, 400), "home tile drawn");
    press(&mut scene, |b| *b == Button::Who);
    assert!(scene.profile_width() > 0);
    for b in [
        Button::Disable,
        Button::Rotate,
        Button::Run(Op::Review("dm".into(), "maja".into(), None)),
    ] {
        assert!(has(&scene, |c| *c == b));
    }
    paint(&scene);
    scene.social_result(View::Unlocked("dm".into(), page(true)));
    assert!(has(&scene, |b| *b == Button::Call));
    assert!(has(&scene, |b| *b == Button::Run(Op::Safety("dm".into()))));
    // Unlocked, the chat gets its new key at once.
    assert!(has(&scene, |b| *b == Button::Rotate));
    // A plain chat: the switch asks for encryption, history stays reachable.
    let mut plain = dm(1440, 900, with("off", None, None));
    assert!(plain.profile_width() > 0);
    assert!(has(&plain, |b| *b == Button::Run(Op::Prepare)));
    assert!(has(&plain, |b| *b == Button::History));
    press(&mut plain, |b| *b == Button::Run(Op::Prepare));
    assert_eq!(plain.take_action(), Some(Action::Social(Op::Prepare)));
    paint(&plain);
    // A phone reaches the profile from the face and the rail from the burger.
    let mut phone = dm(320, 640, friends());
    assert!(has(&phone, |b| *b == Button::Drawer));
    press(&mut phone, |b| *b == Button::Who);
    assert!(phone.floating() && has(&phone, |b| *b == Button::Disable));
    paint(&phone);
}

#[test]
fn composer_note_offers_the_unblocking_action_only_without_the_profile() {
    let mut asked = dm(960, 640, with("requested", Some("maja"), None));
    let (text, action) = asked.composer_off().unwrap();
    assert!(text.contains("Maja"));
    assert!(matches!(action, Some((Button::Run(Op::Prepare), _))));
    paint(&asked);
    press(&mut asked, |b| *b == Button::Run(Op::Prepare));
    assert_eq!(asked.take_action(), Some(Action::Social(Op::Prepare)));
    asked.social_result(View::Error("x"));
    press(&mut asked, |b| *b == Button::Who);
    assert!(asked.composer_off().unwrap().1.is_none());
    assert!(
        has(&asked, |b| *b == Button::Disable),
        "decline stays in the profile"
    );
    let waiting = dm(960, 640, with("requested", Some("leon"), None));
    assert!(waiting.composer_off().unwrap().1.is_none());
    let mut protected = dm(960, 640, with("off", None, Some("2026-01-01T00:00:00Z")));
    press(&mut protected, |b| *b == Button::Disable);
    assert!(matches!(
        protected.social.security,
        Some(Security::Disable(_))
    ));
    assert!(
        dm(960, 640, with("off", None, None))
            .composer_off()
            .is_none()
    );
}

#[test]
fn an_incoming_call_adds_decline_beside_the_call_in_the_header() {
    let mut scene = dm(1280, 720, with("off", None, None));
    scene
        .social
        .ringing
        .insert("dm".into(), (0, Some("maja".into())));
    assert!(has(&scene, |b| *b == Button::Run(Op::Decline("dm".into()))));
    let call = at(&scene, |b| *b == Button::Call).unwrap();
    assert!(call.y < room::HEAD);
    paint(&scene);
}

#[test]
fn a_locked_chat_keeps_its_call_pills_and_says_why_they_do_nothing() {
    for (w, h) in [(320, 640), (1280, 720)] {
        let mut scene = dm(w, h, friends());
        assert!(!has(&scene, |b| matches!(b, Button::Call | Button::Camera)));
        press(&mut scene, |b| *b == Button::Refused("camera"));
        assert!(scene.take_action().is_none());
        assert!(scene.voice.as_ref().unwrap().current.is_none());
        let (card, close, _) = scene.refusal_layout().expect("reason shown");
        assert!(card.y >= room::HEAD && close.x + close.width as i32 <= w as i32);
        paint(&scene);
        press(&mut scene, |b| *b == Button::CloseNotice);
        assert!(scene.refusal_layout().is_none());
        // Unlocking lifts the refusal and gives the pills back.
        press(&mut scene, |b| *b == Button::Refused("phone"));
        scene.social_result(View::Unlocked("dm".into(), page(true)));
        assert!(scene.refusal_layout().is_none());
        assert!(has(&scene, |b| *b == Button::Call) && has(&scene, |b| *b == Button::Camera));
    }
}

#[test]
fn the_camera_pill_calls_and_opens_the_camera_page_once_connected() {
    let mut scene = dm(1280, 720, with("off", None, None));
    press(&mut scene, |b| *b == Button::Camera);
    assert_eq!(scene.voice.as_ref().unwrap().direct(), Some("dm"));
    assert!(
        !scene.shell.media_open,
        "nothing to show before the call connects"
    );
    for generation in 0..8 {
        scene.voice_update(stellarr_client::voice::Update::Connected(generation));
    }
    assert!(scene.voice.as_ref().unwrap().connected);
    assert!(scene.shell.media_open && scene.social.friends.camera.is_none());
    // In the call the pills stay, the call one pressed.
    scene.media_action(Control::Media);
    assert!(!scene.shell.media_open);
    assert!(scene.in_this_call() && has(&scene, |b| *b == Button::Call));
    press(&mut scene, |b| *b == Button::Camera);
    assert!(scene.shell.media_open);
    paint(&scene);
}

#[test]
#[ignore = "write synthetic Friends previews"]
fn preview_friends() {
    use std::io::Write;
    use stellarr_client::social::Invite;
    let dir = std::path::PathBuf::from(std::env::var_os("STELLARR_PREVIEW_DIR").unwrap());
    for (w, h) in [(1440, 900), (1280, 720), (680, 800), (320, 640)] {
        for name in [
            "online",
            "all",
            "pending",
            "blocked",
            "add",
            "answer",
            "empty",
            "search",
            "menu",
            "confirm",
            "profile",
            "dm",
            "dm-profile",
            "dm-plain",
            "dm-asked",
            "dm-lines",
            "dm-refused",
            "dm-changed",
            "dm-unlock",
            "dm-safety",
            "dm-backup",
            "dm-pin",
        ] {
            let fixture = || {
                use stellarr_client::social::Request;
                let mut list = friends();
                list.friends[1].user.profile.presence = "idle".into();
                list.friends[4].user.profile.presence = "offline".into();
                list.friends[0].since = Some("2026-03-14T10:00:00Z".into());
                list.requests[0].sent_at = Some("2026-12-20T18:00:00Z".into());
                let mut kuba = person("kuba");
                kuba.display_name = "Kuba Lis".into();
                list.requests.push(Request {
                    id: "out".into(),
                    user: kuba,
                    direction: "outgoing".into(),
                    sent_at: Some("2026-12-14T18:00:00Z".into()),
                });
                list.blocked.push(person("zenon"));
                list
            };
            let mut scene = home(w, h);
            scene.social_result(View::List(fixture()));
            let tab = |s: &mut ChatScene, t: Tab| s.navigate(&Button::Tab(t));
            match name {
                "all" => _ = tab(&mut scene, Tab::All),
                "pending" => _ = tab(&mut scene, Tab::Pending),
                "blocked" => _ = tab(&mut scene, Tab::Blocked),
                "add" | "answer" => {
                    tab(&mut scene, Tab::Add);
                    scene.event(Event::Text("nowy".into()), 0);
                    if name == "answer" {
                        scene.social_result(View::Invited(
                            "nowy".into(),
                            Invite::Unknown,
                            fixture(),
                        ));
                    }
                }
                "empty" => _ = scene.social_result(View::List(State::default())),
                "search" => _ = scene.event(Event::Text("zzz".into()), 0),
                "menu" | "confirm" => {
                    let id = scene.social.people()[0].user.id.clone();
                    scene.friends_nav(&Button::Menu(id.clone()));
                    if name == "confirm" {
                        scene.friends_nav(&Button::Ask(Op::Block(id)));
                    }
                }
                "profile" => {
                    scene.open_person_card(&Button::Profile("maja".into()));
                }
                "dm-plain" | "dm-asked" => {
                    let mut list = fixture();
                    list.conversations[0].encryption = Some(Encryption {
                        state: if name == "dm-plain" {
                            "off"
                        } else {
                            "requested"
                        }
                        .into(),
                        requested_by_id: Some("maja".into()),
                        enabled_at: None,
                        current_epoch_id: None,
                    });
                    scene.social_result(View::Conversation(list, "dm".into(), page(false)));
                }
                "dm-lines" => {
                    let mut list = fixture();
                    list.conversations[0].encryption = Some(Encryption {
                        state: "requested".into(),
                        requested_by_id: Some("maja".into()),
                        enabled_at: None,
                        current_epoch_id: None,
                    });
                    let mut history = page(true);
                    for m in &mut history.messages {
                        m.encrypted = None;
                        m.decrypted = false;
                    }
                    history.messages.truncate(3);
                    for (id, kind, actor) in [
                        ("on", "encryption_enabled", "maja"),
                        ("off", "encryption_disabled", "leon"),
                        ("keys", "keys_reset", "maja"),
                        ("ask", "encryption_requested", "maja"),
                    ] {
                        let mut m = page(true).messages.remove(0);
                        m.id = id.into();
                        m.author = person(actor);
                        m.content.clear();
                        m.encrypted = None;
                        m.decrypted = false;
                        m.system = Some([("kind", kind), ("actorId", actor)].into_iter().collect());
                        history.messages.push(m);
                    }
                    scene.voice = Some(stellarr_client::voice::fixture());
                    scene.social_result(View::Conversation(list, "dm".into(), history));
                }
                "dm-unlock" | "dm-safety" | "dm-backup" | "dm-pin" => {
                    use stellarr_client::social::Secret;
                    scene.social_result(View::Conversation(fixture(), "dm".into(), page(false)));
                    match name {
                        "dm-unlock" => {
                            press(&mut scene, |b| *b == Button::Unlock);
                            scene.event(Event::Text("ABCD-1234".into()), 0);
                        }
                        "dm-safety" => {
                            scene.social_result(View::Unlocked("dm".into(), page(true)));
                            scene.social_result(View::Safety(
                                "48213 90572 11846 30958 77210 46385 92017 55432 10398 66721 30495 81726"
                                    .into(),
                            ));
                        }
                        "dm-backup" => {
                            scene.social.security = Some(Security::Backup(Secret::new(
                                "9F3A41C2-7B0E55D1-C48A2F96-13E7B0D4-A2C95E18-6F04D37B-E19B82A5-5C7D03F6"
                                    .into(),
                            )));
                        }
                        _ => {
                            scene.social.security = Some(Security::Renew);
                            scene.social.backup = Some(Backup {
                                legacy: true,
                                remaining: Some(10),
                            });
                            scene.event(Event::Text("1234".into()), 0);
                        }
                    }
                }
                "dm-changed" => {
                    // A changed code opens the chat read only.
                    scene.voice = Some(stellarr_client::voice::fixture());
                    scene.social_result(View::Conversation(fixture(), "dm".into(), page(false)));
                    scene.social_result(View::History("dm".into(), page(true)));
                }
                "dm-refused" => {
                    scene.voice = Some(stellarr_client::voice::fixture());
                    scene.social_result(View::Conversation(fixture(), "dm".into(), page(false)));
                    press(&mut scene, |b| *b == Button::Refused("phone"));
                }
                "dm" | "dm-profile" => {
                    scene.social_result(View::Conversation(fixture(), "dm".into(), page(false)));
                    if name == "dm-profile" {
                        press(&mut scene, |b| *b == Button::Profile("maja".into()));
                    }
                }
                _ => {}
            }
            let mut s = Surface::new(w, h);
            scene.draw(&mut s);
            let mut file = std::io::BufWriter::new(
                std::fs::File::create(dir.join(format!("friends-{name}-{w}.ppm"))).unwrap(),
            );
            write!(file, "P6\n{w} {h}\n255\n").unwrap();
            for px in s.pixels().as_chunks::<4>().0 {
                file.write_all(&px[..3]).unwrap()
            }
        }
    }
}

#[test]
fn an_invite_from_the_member_menu_answers_quietly() {
    use stellarr_client::social::Invite;
    let mut scene = chat();
    scene.shell.relation = Some(Op::Invite("nowy".into()));
    scene.social_result(View::Invited("nowy".into(), Invite::AlreadySent, friends()));
    assert!(!scene.social.open && scene.shell.relation.is_none());
    assert_eq!(scene.social.list.friends.len(), 7);
    assert_eq!(
        scene.live.as_ref().unwrap().notice,
        invite_text(Invite::AlreadySent, "nowy")
    );
}

#[test]
fn a_message_from_a_card_opens_the_chat_and_sends_it() {
    for w in [680, 1280] {
        let mut scene = home(w, 720);
        scene.social_result(View::List(plain(friends())));
        press(&mut scene, |b| *b == Button::Profile("maja".into()));
        scene.take_action();
        scene.event(Event::Text("hej".into()), 0);
        scene.event(Event::Key(Key::Enter), 0);
        assert_eq!(
            scene.take_action(),
            Some(Action::Social(Op::Open("maja".into())))
        );
        assert!(scene.shell.card.is_none());
        scene.social_result(View::Conversation(
            plain(friends()),
            "dm".into(),
            page(false),
        ));
        assert!(matches!(
            scene.take_profile_send(),
            Some(Op::Send { peer, text, .. }) if peer == "maja" && text == "hej"
        ));
        assert!(!scene.floating() && scene.social.home.profile.is_none());
    }
}

#[test]
fn the_dm_profile_opens_the_full_card_and_a_security_step_closes_it() {
    let mut scene = chat();
    scene.resize(1440, 900);
    scene.open_social();
    scene.take_action();
    scene.social_result(View::Conversation(
        plain(friends()),
        "dm".into(),
        page(false),
    ));
    press(&mut scene, |b| *b == Button::FullProfile);
    assert_eq!(
        scene.take_action(),
        Some(Action::Social(Op::Profile("maja".into(), None)))
    );
    assert!(scene.shell.card.is_some());
    paint(&scene);
    // From the open conversation's own card the text waits in its composer.
    scene.event(Event::Text("hej".into()), 0);
    scene.event(Event::Key(Key::Enter), 0);
    assert!(scene.take_action().is_none() && scene.shell.card.is_none());
    assert_eq!(scene.social.field.body, "hej");
    // A security step that opens takes over from the card.
    let mut scene = chat();
    scene.resize(1440, 900);
    scene.open_social();
    scene.take_action();
    scene.social_result(View::Conversation(friends(), "dm".into(), page(false)));
    scene.social_result(View::Unlocked("dm".into(), page(false)));
    press(&mut scene, |b| *b == Button::FullProfile);
    assert!(scene.shell.card.is_some());
    scene.social_result(View::Safety("1".repeat(60)));
    assert!(scene.shell.card.is_none());
}
