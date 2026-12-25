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
        scene.focus_on(Button::Tab(Tab::Online));
        for (key, tab) in [
            (Key::Right, Tab::All),
            (Key::End, Tab::Blocked),
            (Key::Right, Tab::Online),
            (Key::Left, Tab::Blocked),
            (Key::Home, Tab::Online),
            (Key::Left, Tab::Blocked),
            // Ctrl held with a key changes nothing outside a field.
            (Key::Far(Far::Top), Tab::Online),
            (Key::Far(Far::WordLeft), Tab::Blocked),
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

/// With `pointer: coarse` a window as wide as a desk's has the web's 44 px
/// too, and what stands beside a button keeps out of it.
#[test]
fn a_finger_has_larger_buttons_in_a_wide_window() {
    let mut scene = home(1440, 900);
    scene.pointer_coarse(true);
    let place = |s: &ChatScene, b: Button| at(s, |c| *c == b).unwrap();
    let size = |r: Rect| (r.width, r.height);
    let bell = place(&scene, Button::Footer(Control::Notifications));
    let add = place(&scene, Button::Tab(Tab::Add));
    assert_eq!((bell.y, size(bell)), (4, (44, 44)));
    assert_eq!((add.y, add.height, add.x), (4, 44, bell.x + 44 + 12));
    assert_eq!(size(place(&scene, Button::NewChat)), (44, 44));
    let row = place(&scene, Button::Profile("leon".into()));
    let mut end = row.x + row.width as i32 + 12;
    for b in [
        Button::Run(Op::Open("leon".into())),
        Button::CallPerson("leon".into()),
        Button::Menu("leon".into()),
    ] {
        assert_eq!(place(&scene, b), Rect::new(end, row.y, 44, 44));
        end += 48;
    }
    let near = place(&scene, Button::Near("leon".into()));
    let write = place(&scene, Button::WriteNear("leon".into()));
    assert_eq!((write.y, size(write)), (near.y, (44, 44)));
    assert_eq!(near.x + near.width as i32, write.x);
    paint(&scene);
    // The button of the form stands beside a lower field.
    press(&mut scene, |b| *b == Button::Tab(Tab::Add));
    let (field, send) = (place(&scene, Button::Input), place(&scene, Button::Submit));
    assert_eq!((send.height, field.height, field.y), (44, 40, send.y + 2));
    paint(&scene);
    let mut list = friends();
    list.requests[0].direction = "outgoing".into();
    scene.social_result(View::Sync(list));
    press(&mut scene, |b| *b == Button::Tab(Tab::Pending));
    let cancel = place(&scene, Button::Run(Op::Dismiss("pending".into())));
    assert_eq!(cancel.height, 44);
    // An empty list's button is not cut at the end of its page.
    scene.social_result(View::Sync(friends_only(vec![])));
    let invite = place(&scene, Button::Invite);
    assert_eq!(invite.height, 44);
    paint(&scene);
    // The two panels beside a conversation close by the same cross.
    let mut scene = dm(1440, 900, friends());
    scene.pointer_coarse(true);
    let cross = place(&scene, Button::HideProfile);
    assert_eq!((cross.y, size(cross)), (4, (44, 44)));
    // Over the messages and in place of the field alike.
    let unlock = scene.social_buttons().into_iter();
    let tall: Vec<_> = unlock
        .filter(|(b, ..)| *b == Button::Unlock)
        .map(|(_, r, _)| r.height)
        .collect();
    assert!(!tall.is_empty() && tall.iter().all(|h| *h == 44));
    paint(&scene);
}

/// The browser rounds the button and its label one by one, and the rows
/// stand 0.4 px over a whole one: its letters start 10 px down, not 11.
#[test]
fn a_rows_label_stands_where_the_browser_has_it() {
    let mut scene = home(1280, 720);
    let mut list = friends();
    list.requests[0].direction = "outgoing".into();
    list.blocked.push(person("zenon"));
    scene.social_result(View::Sync(list));
    let rows = [
        (Tab::Pending, Op::Dismiss("pending".into())),
        (Tab::Blocked, Op::Unblock("zenon".into())),
    ];
    for (tab, op) in rows {
        press(&mut scene, |b| *b == Button::Tab(tab));
        let r = at(&scene, |b| *b == Button::Run(op.clone())).unwrap();
        let mut s = Surface::new(1280, 720);
        scene.draw(&mut s);
        let lit = |y: usize| {
            let row = (r.y as usize + y) * 1280 + r.x as usize;
            let row = &s.pixels().as_chunks::<4>().0[row..][..r.width as usize];
            row.iter().any(|p| p[1] > 200)
        };
        assert_eq!((0..r.height as usize).find(|y| lit(*y)), Some(10), "{op:?}");
    }
}

#[test]
fn the_search_of_friends_selects_and_erases_as_any_field() {
    let mut scene = home(960, 640);
    press(&mut scene, |b| *b == Button::Input);
    scene.event(Event::Text("leon nowy".into()), 0);
    scene.event(Event::Extend(Key::Far(Far::WordLeft)), 0);
    paint(&scene);
    scene.event(Event::Key(Key::Copy), 0);
    assert_eq!(scene.take_action(), Some(Action::Copy("nowy".into())));
    scene.event(Event::Key(Key::Backspace), 0);
    scene.event(Event::Key(Key::Far(Far::EraseWord)), 0);
    assert_eq!(scene.social.home.query.body, "");
}

/// A plain word of 16 px is a heading's elsewhere and has its weight.
#[test]
fn the_larger_words_of_a_phones_fields_are_no_heavier() {
    for (width, sizes) in [(1280, [13, 13, 14]), (420, [16; 3])] {
        let scene = home(width, 720);
        for (i, size) in sizes.into_iter().enumerate() {
            let r = Rect::new(20, 120, 380, if width == 420 { 44 } else { 32 });
            let draft = Draft::default();
            let line = match i {
                0 => scene.side_line(&Button::Find, r).unwrap(),
                1 => scene.side_line(&Button::Input, r).unwrap(),
                _ => crate::social::home::SideLine::secret(&draft, r, scene.dm_step_letters()),
            };
            assert_eq!(line.face, Face::new(size, 400), "{width} {i}");
        }
    }
}

#[test]
fn a_press_in_a_field_of_this_side_puts_the_caret_there_and_a_drag_selects() {
    for (field, tab) in [
        (Button::Find, Tab::Online),
        (Button::Input, Tab::All),
        (Button::Input, Tab::Add),
    ] {
        let mut scene = home(1280, 720);
        press(&mut scene, |b| *b == Button::Tab(tab));
        press(&mut scene, |b| *b == field);
        scene.event(Event::Text("leon nowy".into()), 0);
        let line = |c: &ChatScene| {
            let r = at(c, |b| *b == field).unwrap();
            let line = c.side_line(&field, r).unwrap();
            [0, 2, 5, 7, 9].map(|n| line.start + line.face.caret_x(&line.shown, n) as i32)
        };
        let [start, le, leon, no, end] = line(&scene);
        let y = at(&scene, |b| *b == field).unwrap().y + 12;
        let picked = |c: &ChatScene| {
            let home = &c.social.home;
            let draft = match tab {
                Tab::Online => &home.recent,
                Tab::Add => &c.social.friends.add,
                _ => &home.query,
            };
            (draft.selection(), draft.caret)
        };
        let press = |c: &mut ChatScene, x, now| {
            c.event(Event::Move(x, y), now);
            c.event(Event::Down, now);
            c.event(Event::Up, now);
        };
        press(&mut scene, le, 1000);
        assert_eq!(picked(&scene), (2..2, 2));
        press(&mut scene, le, 1100);
        assert_eq!(picked(&scene).0, 0..4, "the word");
        // With Shift from there, by words as it was made.
        scene.hold_shift(true);
        press(&mut scene, no, 3000);
        scene.hold_shift(false);
        assert_eq!(picked(&scene).0, 0..9);
        // Held on from a press, beyond the field too, it selects.
        scene.event(Event::Move(leon, y), 5000);
        scene.event(Event::Down, 5000);
        scene.event(Event::Move(end + 400, y + 90), 5000);
        assert_eq!(picked(&scene), (5..9, 9));
        scene.event(Event::Move(start - 9, y), 5000);
        assert_eq!(picked(&scene), (0..5, 0));
        scene.event(Event::Up, 5000);
        scene.event(Event::Key(Key::Copy), 5000);
        let copied = scene.take_action();
        assert_eq!(copied, Some(Action::Copy("leon ".into())));
    }
}

#[test]
fn the_caret_of_a_field_of_this_side_blinks_while_nothing_is_selected() {
    use stellarr_ui::motion::Reduce;
    let page = |tab, field| {
        let mut scene = home(1280, 720);
        press(&mut scene, |b| *b == Button::Tab(tab));
        press(&mut scene, |b| *b == field);
        scene
    };
    let mut code = dm(1280, 720, friends());
    press(&mut code, |b| *b == Button::Unlock);
    code.take_action();
    let fields = [
        page(Tab::Online, Button::Find),
        page(Tab::All, Button::Input),
        page(Tab::Add, Button::Input),
        code,
    ];
    for (i, mut scene) in fields.into_iter().enumerate() {
        let mut s = Surface::recorder(1280, 720);
        let mut drawn = |scene: &ChatScene, now| {
            s.frame(now, Reduce::Setting);
            s.reset();
            scene.draw(&mut s);
            s.commands().len()
        };
        scene.event(Event::Text("leon".into()), 1000);
        let lit = drawn(&scene, 1400);
        let blinks = [1500, 2000].map(|now| drawn(&scene, now));
        assert_eq!(blinks, [lit - 1, lit], "{i}");
        scene.event(Event::Key(Key::SelectAll), 3000);
        let still = [3000, 3500].map(|now| drawn(&scene, now));
        assert_eq!(still[0], still[1], "{i}");
    }
}

#[test]
fn a_long_name_moves_under_the_caret_only_when_it_would_not_show() {
    let mut scene = home(960, 640);
    press(&mut scene, |b| *b == Button::Input);
    scene.event(Event::Text("szukana osoba ".repeat(9)), 0);
    let line = |c: &ChatScene| {
        let r = at(c, |b| *b == Button::Input).unwrap();
        let line = c.side_line(&Button::Input, r).unwrap();
        assert!(line.clip.contains(line.caret.x, line.y + 4));
        (line.start, line.clip)
    };
    let (start, clip) = line(&scene);
    assert!(start < clip.x);
    // Two presses in its middle are on one word, which stays where it was.
    scene.event(
        Event::Move(clip.x + clip.width as i32 / 2, clip.y + 12),
        1000,
    );
    for now in [1000, 1100] {
        scene.event(Event::Down, now);
        scene.event(Event::Up, now);
        assert_eq!(line(&scene).0, start);
    }
    assert!(!scene.social.home.query.selection().is_empty());
    scene.event(Event::Key(Key::Home), 0);
    assert_eq!(line(&scene).0, clip.x);
}

#[test]
fn search_narrows_lists_but_not_requests_and_offers_a_way_back() {
    let mut scene = home(960, 640);
    scene.event(Event::Text("zzz".into()), 0);
    assert_eq!(
        scene.social.people().len(),
        7,
        "the field waits for a press"
    );
    press(&mut scene, |b| *b == Button::Input);
    scene.event(Event::Text("zzz".into()), 0);
    assert!(scene.social.people().is_empty());
    paint(&scene);
    press(&mut scene, |b| *b == Button::ClearSearch);
    assert_eq!(scene.social.people().len(), 7);
    scene.event(Event::Key(Key::Enter), 0);
    assert!(scene.take_action().is_none(), "a bare Enter opens no one");
    press(&mut scene, |b| *b == Button::Tab(Tab::Pending));
    press(&mut scene, |b| *b == Button::Input);
    scene.event(Event::Text("zzz".into()), 0);
    assert_eq!(scene.social.people().len(), 1);
    scene.event(Event::Key(Key::Enter), 0);
    assert!(scene.take_action().is_none());
    // What was typed goes on to the next list, and Escape empties it.
    press(&mut scene, |b| *b == Button::Tab(Tab::All));
    assert!(scene.social.people().is_empty());
    press(&mut scene, |b| *b == Button::Input);
    for _ in 0..2 {
        scene.event(Event::Key(Key::Escape), 0);
        assert!(scene.social.open && scene.social.people().len() == 7);
    }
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
    press(&mut scene, |b| *b == Button::Input);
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
        scene.answer_in_private(false);
        assert!(scene.social.friends.ask.is_none() && scene.take_action().is_none());
        press(&mut scene, |b| *b == Button::Menu(first.clone()));
        scene.event(Event::Key(Key::Escape), 0);
        assert!(scene.social.friends.menu.is_none() && scene.social.open);
        press(&mut scene, |b| *b == Button::Menu(first.clone()));
        press(&mut scene, |b| *b == Button::Ask(Op::Block(first.clone())));
        scene.answer_in_private(true);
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
    scene.focus_on(accept.clone());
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
    let active = column(Button::Near("maja".into())).expect("maja is listed as active");
    assert!(column(Button::WriteNear("maja".into())).is_some());
    paint(&wide);
    // The card hangs off the row that was pressed: the one in the activity
    // column opens to its left.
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

/// Friends enough to scroll, all of them around.
fn crowd(w: u32, h: u32, n: usize) -> ChatScene {
    use stellarr_client::social::Friend;
    let mut scene = home(w, h);
    let friends = (0..n).map(|i| {
        let mut user = person(&format!("p{i:02}"));
        user.display_name = format!("Osoba {i:02}");
        user.profile.presence = "online".into();
        Friend { user, since: None }
    });
    let mut list = friends_only(friends.collect());
    list.requests = crate::social::tests::friends().requests;
    scene.social_result(View::Sync(list));
    scene
}
fn friends_only(friends: Vec<stellarr_client::social::Friend>) -> State {
    State {
        friends,
        ..Default::default()
    }
}

#[test]
fn the_page_scrolls_by_the_wheels_own_distance_and_cuts_rows_at_its_edges() {
    let mut scene = crowd(1280, 400, 30);
    let row = |s: &ChatScene, i: usize| {
        let id = format!("p{i:02}");
        at(s, |b| *b == Button::Profile(id.clone()))
    };
    let top = row(&scene, 0).unwrap();
    assert_eq!((top.y, top.height), (52 + 20 + 32 + 32 + 22, 44));
    scene.event(Event::Move(600, 250), 0);
    scene.event(Event::Scroll(7), 0);
    assert_eq!(row(&scene, 0).unwrap().y, top.y - 7);
    // The search goes with the rows; a row under the header keeps the part
    // of it that shows, for the pointer and for a reader.
    scene.event(Event::Scroll(153), 0);
    assert!(at(&scene, |b| *b == Button::Input).is_none() && row(&scene, 0).is_none());
    let cut = row(&scene, 1).unwrap();
    assert_eq!((cut.y, cut.height), (52, 44 - 8));
    let tree = crate::accessibility::Snapshot::new(1., None, Some(&scene));
    let read = tree.items.iter();
    let mut read = read.filter(|i| i.node.label() == Some("Osoba 01"));
    let bounds = read.next().unwrap().node.bounds().unwrap();
    assert_eq!((bounds.y0, bounds.y1), (52., 88.));
    // The pointer lights what came under it.
    assert!(scene.social.hover.is_some());
    // The end leaves 32 px under the last row.
    scene.event(Event::Scroll(50_000), 0);
    assert_eq!(scene.social.home.page, scene.page_max());
    let last = row(&scene, 29).unwrap();
    assert_eq!(last.y + last.height as i32, 400 - 32);
    paint(&scene);
    // A shorter list stays within its reach.
    let few = crowd(1280, 400, 2).social.list.friends;
    scene.social_result(View::Sync(friends_only(few)));
    assert_eq!(scene.social.home.page, 0);
}

#[test]
fn each_list_scrolls_alone_and_the_last_person_around_can_be_reached() {
    let mut scene = crowd(1280, 400, 30);
    let near = |s: &ChatScene, id: &str| at(s, |b| *b == Button::Near(id.into()));
    assert!(near(&scene, "p29").is_none());
    scene.event(Event::Move(1200, 200), 0);
    scene.event(Event::Scroll(30), 0);
    assert_eq!(near(&scene, "p00").unwrap(), Rect::new(1033, 52, 195, 26));
    scene.event(Event::Scroll(50_000), 0);
    let last = near(&scene, "p29").unwrap();
    assert_eq!(last.y + last.height as i32, 400 - 16);
    assert_eq!((scene.social.home.page, scene.dm_rail_scroll()), (0, 0));
    paint(&scene);
    // Its row lights up and brings the way to write.
    scene.event(Event::Move(last.x + 5, last.y + 5), 0);
    press(&mut scene, |b| *b == Button::WriteNear("p29".into()));
    assert_eq!(
        scene.take_action(),
        Some(Action::Social(Op::Open("p29".into())))
    );
}

#[test]
fn a_thumb_drags_its_list_and_a_press_past_it_turns_a_page() {
    use home::List;
    let mut scene = crowd(1280, 400, 30);
    // As Chrome paints it, beside the column of people.
    let mark = scene.side_bar(List::Page).unwrap().mark();
    assert_eq!((mark.x, mark.width), (1011, 3));
    for list in [List::Page, List::Nearby] {
        let bar = |s: &ChatScene| s.side_bar(list).unwrap();
        let (thumb, track) = (bar(&scene).thumb(), bar(&scene).track());
        let x = thumb.x + 4;
        scene.event(Event::Move(x, thumb.y + 10), 0);
        scene.event(Event::Down, 0);
        // The hand may leave the bar and the window while it holds.
        scene.event(Event::Move(640, thumb.y + 40), 0);
        assert!(scene.social.hover.is_none());
        scene.event(Event::Leave, 0);
        scene.event(Event::Move(640, thumb.y + 60), 0);
        let held = bar(&scene).at;
        assert!(held > 0 && held == bar(&scene).under(thumb.y + 50));
        scene.event(Event::Up, 0);
        scene.event(Event::Move(x, thumb.y + 90), 0);
        assert_eq!(bar(&scene).at, held, "let go");
        scene.event(Event::Scroll(-50_000), 0);
        scene.event(Event::Move(x, track.y + track.height as i32 - 2), 0);
        scene.event(Event::Down, 0);
        scene.event(Event::Up, 0);
        assert_eq!(bar(&scene).at, track.height as i32 * 7 / 8);
        paint(&scene);
    }
    assert!(scene.take_action().is_none());
}

#[test]
fn a_row_a_reader_goes_to_comes_into_view_and_its_menu_takes_the_keyboard() {
    let mut scene = crowd(1280, 400, 30);
    let last = Button::Menu("p29".into());
    for i in 20..30 {
        for of in [Button::Profile, Button::Menu] {
            let focus = of(format!("p{i}"));
            scene.focus_on(focus.clone());
            let shown = at(&scene, |b| *b == focus).expect("in view");
            assert!(shown.height >= 32);
        }
    }
    assert!(scene.social.home.focus.as_ref() == Some(&last));
    // Enter opens the menu with the keyboard in it, where Tab stays, and
    // Escape gives it back to the button.
    scene.event(Event::Key(Key::Enter), 0);
    let remove = Button::Ask(Op::Remove("p29".into()));
    assert!(scene.social.home.focus.as_ref() == Some(&remove));
    scene.event(Event::Tab { reverse: false }, 0);
    scene.event(Event::Tab { reverse: false }, 0);
    assert!(scene.social.home.focus.as_ref() == Some(&remove));
    scene.event(Event::Key(Key::Escape), 0);
    assert!(scene.social.friends.menu.is_none());
    assert!(scene.social.home.focus.as_ref() == Some(&last));
}

#[test]
fn a_reader_gets_to_the_friends_scrolled_out_of_view() {
    use crate::accessibility::{Target, read_through};
    let mut scene = crowd(1280, 400, 30);
    let mut last = 0;
    for back in [false, true] {
        scene.social.home.focus = None;
        let names = read_through(&mut scene, back, |t| matches!(t, Target::Social(_)));
        // Each one's row and what it holds, on the page and beside it.
        let of = |i: usize| {
            let own = format!("Osoba {i:02}");
            names.iter().filter(|n| n.contains(&own)).count()
        };
        assert!(of(0) > 1 && (1..30).all(|i| of(i) == of(0)), "{names:?}");
        assert!(back || last == 0);
        last = scene.page_scroll();
    }
    assert_eq!(last, 0);
}

#[test]
fn from_768_px_the_header_is_one_row_and_its_tabs_scroll() {
    let mut scene = home(768, 600);
    let add = at(&scene, |b| *b == Button::Tab(Tab::Add)).unwrap();
    let words = Face::new(13, 600).width(web!("friends.addFriend"));
    assert_eq!((add.y, add.height, add.width), (10, 32, words + 51));
    assert_eq!(add.x + add.width as i32, 768 - 20);
    for tab in [Tab::Online, Tab::Blocked] {
        scene.navigate(&Button::Tab(tab));
        let r = at(&scene, |b| *b == Button::Tab(tab)).unwrap();
        let whole = scene.tab_width(tab).min(scene.strip_view().width as i32);
        assert_eq!((r.y, r.width as i32), (10, whole));
        assert!(r.x + r.width as i32 <= add.x - 12);
    }
    // The wheel over them brings the first back.
    let blocked = at(&scene, |b| *b == Button::Tab(Tab::Blocked)).unwrap();
    assert!(scene.strip_max() > 0);
    scene.event(Event::Move(blocked.x + 4, blocked.y + 4), 0);
    scene.event(Event::Scroll(-500), 0);
    assert_eq!(scene.strip_scroll(), 0);
    paint(&scene);
}

#[test]
fn the_bell_opens_the_inbox_over_the_page_and_lets_presses_through() {
    let bell = Button::Footer(Control::Notifications);
    for (w, side, gap) in [(1280, 34, 12), (360, 44, 8)] {
        let mut scene = home(w, 720);
        scene.inbox_unread = 120;
        let r = at(&scene, |b| *b == bell).unwrap();
        let add = at(&scene, |b| *b == Button::Tab(Tab::Add)).unwrap();
        assert_eq!((r.width, r.height), (side, side));
        assert_eq!(r.x + side as i32 + gap, add.x);
        assert!(scene.strip_view().intersection(r).is_none());
        press(&mut scene, |b| *b == bell);
        assert!(scene.social.open && scene.inbox_open());
        paint(&scene);
        // The bell closes it again, though the first page is still read.
        press(&mut scene, |b| *b == bell);
        assert!(!scene.inbox_open(), "{w}");
    }
    let mut scene = home(1280, 720);
    press(&mut scene, |b| *b == bell);
    press(&mut scene, |b| *b == Button::Tab(Tab::All));
    assert!(!scene.inbox_open());
    assert!(scene.social.home.tab == Tab::All, "the press went on");
    // Keys come back to the bell they opened it from.
    scene.focus_on(bell.clone());
    scene.event(Event::Key(Key::Enter), 0);
    assert!(scene.inbox_open());
    scene.event(Event::Key(Key::Escape), 0);
    assert!(!scene.inbox_open() && scene.social.home.focus == Some(bell));
}

/// A conversation's header has the same bell, before its last button.
#[test]
fn the_bell_opens_the_inbox_over_a_conversation_and_keeps_it() {
    let bell = |b: &Button| *b == room::BELL;
    for w in [1280, 360] {
        let mut scene = dm(w, 720, friends());
        let r = at(&scene, bell).unwrap();
        assert!(at(&scene, |b| *b == Button::Camera).unwrap().x < r.x);
        let last = at(&scene, |b| matches!(b, Button::Profile(_)));
        assert!(last.is_none_or(|last| r.x < last.x));
        // The bar's own edge is a clear pixel past its last button.
        let last = last.unwrap_or(r);
        let pad = if w < 768 { 12 } else { 20 };
        assert_eq!(last.x + last.width as i32 + 1 + pad, scene.room_span().1);
        press(&mut scene, bell);
        assert!(scene.social.open && scene.inbox_open());
        assert_eq!(scene.bell_place(), Some(r));
        paint(&scene);
        press(&mut scene, bell);
        assert!(!scene.inbox_open() && scene.social.conversation.is_some());
    }
    // Under the profile's drawer it neither answers nor says its name.
    let mut scene = dm(800, 720, friends());
    press(&mut scene, |b| *b == Button::Who);
    assert!(scene.floating() && scene.bell_place().is_none());
}

#[test]
fn a_row_menu_stands_beside_its_button_and_lets_presses_through() {
    let open = |w: u32| {
        let mut scene = home(w, 720);
        press(&mut scene, |b| *b == Button::Menu("adam".into()));
        let button = at(&scene, |b| *b == Button::Menu("adam".into())).unwrap();
        (scene.menu_card().unwrap(), button, scene)
    };
    let (card, button, mut scene) = open(1280);
    assert_eq!((card.x, card.y), (button.x + 32 + 8, button.y));
    // It follows its button, and goes when that has scrolled away.
    paint(&scene);
    press(&mut scene, |b| *b == Button::Tab(Tab::All));
    assert!(scene.social.friends.menu.is_none());
    assert!(
        scene.social.home.tab == Tab::All,
        "the press went on to the tab"
    );
    // Its own button only closes it.
    press(&mut scene, |b| *b == Button::Menu("adam".into()));
    assert!(scene.menu_card().is_some());
    press(&mut scene, |b| *b == Button::Menu("adam".into()));
    assert!(scene.menu_card().is_none());
    // Without room to the right it stands to the left.
    let (card, button, _) = open(390);
    assert_eq!((card.x + 200, card.y), (button.x - 8, button.y));
    let mut scene = crowd(1280, 400, 30);
    press(&mut scene, |b| *b == Button::Menu("p01".into()));
    let before = scene.menu_card().unwrap();
    scene.event(Event::Move(600, 300), 0);
    scene.event(Event::Scroll(20), 0);
    assert_eq!(scene.menu_card().unwrap().y, before.y - 20);
    scene.event(Event::Scroll(400), 0);
    assert!(scene.social.friends.menu.is_none());
}

#[test]
fn the_lists_answer_to_the_pointer_while_they_wait_for_the_server() {
    let mut scene = home(1280, 720);
    let open = |id: &str| Button::Run(Op::Open(id.into()));
    press(&mut scene, |b| *b == open("adam"));
    assert_eq!(
        scene.take_action(),
        Some(Action::Social(Op::Open("adam".into())))
    );
    // The same press again waits with the first; another goes on.
    press(&mut scene, |b| *b == open("adam"));
    assert!(scene.take_action().is_none());
    press(&mut scene, |b| *b == Button::Tab(Tab::Pending));
    assert!(scene.social.home.tab == Tab::Pending);
    press(&mut scene, |b| {
        *b == Button::Run(Op::Accept("pending".into()))
    });
    assert_eq!(
        scene.take_action(),
        Some(Action::Social(Op::Accept("pending".into())))
    );
    press(&mut scene, |b| *b == Button::Tab(Tab::Online));
    press(&mut scene, |b| *b == open("maja"));
    scene.take_action();
    // Of two conversations the one pressed last opens, and the answer about
    // the request changes only the lists.
    scene.social_result(View::Conversation(friends(), "dm2".into(), page(false)));
    assert!(scene.social.conversation.is_none());
    let list = || State {
        requests: Vec::new(),
        ..friends()
    };
    scene.social_result(View::List(list()));
    assert_eq!(scene.social.badge(), 0);
    scene.social_result(View::Conversation(list(), "dm".into(), page(false)));
    assert_eq!(scene.social.conversation.as_ref().unwrap().0, "dm");
    assert!(!scene.social.pending);
}

#[test]
fn news_for_the_lists_leave_the_page_as_it_is() {
    let mut scene = home(1280, 300);
    press(&mut scene, |b| *b == Button::Tab(Tab::All));
    press(&mut scene, |b| *b == Button::Input);
    scene.event(Event::Text("a".into()), 0);
    scene.event(Event::Move(600, 250), 0);
    scene.event(Event::Scroll(40), 0);
    let r = at(&scene, |b| matches!(b, Button::Run(Op::Open(_)))).unwrap();
    click(&mut scene, r);
    scene.take_action();
    scene.social_result(View::Error("x"));
    let said = scene.social.notice;
    assert!(!said.is_empty());
    scene.social_result(View::List(friends()));
    assert!(scene.social.home.tab == Tab::All);
    assert_eq!(scene.social.home.query.body, "a");
    assert_eq!(scene.social.home.page, 40);
}

#[test]
fn people_in_a_call_come_first_with_the_call_under_their_name() {
    use stellarr_client::voice::{Member, Roster, Update};
    let mut scene = home(1280, 720);
    let names = |s: &ChatScene| {
        let list = s.nearby().into_iter();
        list.map(|u| u.id.clone()).collect::<Vec<_>>()
    };
    assert_eq!(names(&scene)[0], "adam");
    let call = |sequence, people: &[&str]| {
        let participants = people.iter().map(|id| Member {
            user_id: (*id).into(),
            ..Default::default()
        });
        Update::Roster(Roster {
            channel_id: "dm".into(),
            sequence,
            participants: participants.collect(),
        })
    };
    scene.incoming_call(&call(1, &["maja", "me"]));
    assert_eq!(names(&scene)[..2], ["maja", "adam"]);
    let line = |s: &ChatScene| s.nearby_line(s.social.user("maja").unwrap());
    assert_eq!(line(&scene), web!("profile.inCall"));
    paint(&scene);
    scene.incoming_call(&call(2, &[]));
    assert_eq!(names(&scene)[0], "adam");
    assert_eq!(line(&scene), "W górach");
}

#[test]
fn a_long_name_and_its_handle_share_the_row() {
    // Both fit: the handle keeps its width up to 45 % of the row, or 180 px.
    assert_eq!(share(100, 60, 300), (100, 60));
    assert_eq!(share(100, 400, 600), (100, 180));
    // They do not: each gives way by its length, the handle within its bound.
    assert_eq!(share(300, 100, 208), (150, 50));
    assert_eq!(share(100, 300, 208), (100, 93));
    // Chrome's places after names that end between two pixels.
    let at = |name, shown| handle_pen(68, name, shown) as f64 / 64.;
    for (name, web) in [("Maya Lin", 132.438), ("Ola Kowalska", 160.453)] {
        let shown = name_face().width(name) as i32;
        let off = at(name, shown) - web;
        assert!(off.abs() < 0.1, "{name} is {off} px off");
        assert_eq!(at(name, 40), 116., "cut short");
    }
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
    press(&mut narrow, |b| *b == Button::Who);
    assert!(narrow.floating() && narrow.profile_width() == 0);
    paint(&narrow);
}

/// From 768 px up the conversations stay in reach beside the profile's
/// drawer, with their search, and the keyboard presses what it stands on.
#[test]
fn the_profile_drawer_leaves_the_rail_beside_it() {
    let open = |w| {
        let mut scene = dm(w, 800, friends());
        press(&mut scene, |b| *b == Button::Who);
        assert!(scene.floating(), "{w}");
        scene
    };
    let find = |b: &Button| *b == Button::Find;
    let phone = open(700);
    assert!(!has(&phone, find) && has(&phone, |b| *b == Button::Scrim));
    let mut scene = open(800);
    press(&mut scene, find);
    scene.event(Event::Text("ma".into()), 0);
    assert_eq!(scene.social.home.recent.body, "ma");
    assert!(scene.floating() && scene.social.field.body.is_empty());
    let keys: [fn() -> Event; 2] = [|| Event::Text(" ".into()), || Event::Key(Key::Enter)];
    for key in keys {
        let mut scene = open(800);
        scene.event(key(), 0);
        assert!(scene.floating(), "nothing has the keyboard");
        scene.focus_on(Button::HideProfile);
        scene.event(key(), 0);
        assert!(!scene.floating());
    }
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
    // A locked encrypted chat asks for the code, and the call waits for it.
    let mut locked = home(1280, 720);
    locked.voice = Some(stellarr_client::voice::fixture());
    press(&mut locked, |b| *b == Button::CallPerson("maja".into()));
    locked.take_action();
    locked.social_result(View::Conversation(friends(), "dm".into(), page(false)));
    assert!(locked.voice.as_ref().unwrap().direct().is_none());
    assert!(matches!(locked.social.security, Some(Security::Unlock)));
    locked.social_result(View::Unlocked("dm".into(), page(true)));
    let voice = locked.voice.as_ref().unwrap();
    assert!(voice.direct() == Some("dm") && voice.encrypted());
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
    assert!(head.contains(&Button::Call) && head.contains(&Button::Camera));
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
        Button::Run(Op::Review("dm".into(), "maja".into(), None)),
    ] {
        assert!(has(&scene, |c| *c == b));
    }
    paint(&scene);
    scene.social_result(View::Unlocked("dm".into(), page(true)));
    assert!(has(&scene, |b| *b == Button::Call));
    assert!(has(&scene, |b| *b == Button::Run(Op::Safety("dm".into()))));
    // A plain chat: the switch asks for encryption.
    let mut plain = dm(1440, 900, with("off", None, None));
    assert!(plain.profile_width() > 0);
    assert!(has(&plain, |b| *b == Button::Run(Op::Prepare)));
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

/// `state` in a conversation this device knew encrypted, where the person
/// has not agreed to go on without it.
fn held(state: &str, by: Option<&str>) -> State {
    let mut list = with(state, by, None);
    list.conversations[0].held = true;
    list
}

#[test]
fn a_request_that_waits_leaves_the_composer_and_the_call() {
    for by in ["maja", "leon"] {
        let mut scene = dm(960, 640, with("requested", Some(by), None));
        assert!(scene.composer_off().is_none() && scene.dm_composing());
        // The profile has the switch alone, on once it was asked for here.
        let rows = scene.encryption_rows();
        assert!(rows.len() == 1 && rows[0].switch == Some(by == "leon"));
        scene.focus_on(Button::Input);
        scene.event(Event::Text("Cześć".into()), 0);
        scene.event(Event::Key(Key::Enter), 0);
        assert!(matches!(
            scene.take_action(),
            Some(Action::Social(Op::Send { text, .. })) if text == "Cześć"
        ));
        // Nothing here has keys, so the call says nothing of any.
        let mut scene = dm(1280, 720, with("requested", Some(by), None));
        press(&mut scene, |b| *b == Button::Call);
        let voice = scene.voice.as_ref().unwrap();
        assert!(voice.direct() == Some("dm") && !voice.encrypted(), "{by}");
    }
}

#[test]
fn a_moved_switch_closes_nothing_where_nothing_was_encrypted() {
    let mut scene = dm(1280, 720, with("off", None, None));
    scene.focus_on(Button::Input);
    scene.event(Event::Text("szkic".into()), 0);
    press(&mut scene, |b| *b == Button::Call);
    let shown = |scene: &ChatScene| scene.social.current().unwrap().encryption.clone();
    for (state, by) in [("requested", Some("maja")), ("off", None)] {
        let now = with(state, by, None).conversations.remove(0).encryption;
        scene.social_result(View::Switched("dm".into(), now.clone().unwrap()));
        assert_eq!(shown(&scene), now);
        assert_eq!(scene.voice.as_ref().unwrap().direct(), Some("dm"));
        assert!(scene.social.field.body == "szkic" && scene.social.notice.is_empty());
        assert!(scene.social.current().unwrap().plain());
    }
    // It is no word of the person here where one is still waited for.
    let mut scene = dm(1280, 720, held("off", None));
    let asked = with("requested", Some("maja"), None);
    let asked = asked.conversations[0].encryption.clone().unwrap();
    scene.social_result(View::Switched("dm".into(), asked));
    assert!(!scene.social.current().unwrap().plain() && scene.composer_off().is_some());
}

/// Whether the call's words say that it is encrypted, and whether the lock
/// stands beside the person's name.
fn says_encrypted(scene: &ChatScene) -> [bool; 2] {
    let tree = crate::accessibility::Snapshot::new(1., None, Some(scene));
    let words = [web!("dm.callEncrypted"), web!("e2ee.lock")];
    let heard = tree.items.iter().any(|i| {
        let said = [i.node.label(), i.node.description()];
        (said.iter().flatten()).any(|t| words.iter().any(|w| t.contains(w)))
    });
    [heard, scene.wears_lock(scene.social.current().unwrap())]
}

#[test]
fn a_call_in_the_clear_says_encrypted_only_once_it_is() {
    use stellarr_client::voice::Update;
    let state = || with("on", None, Some("2026-01-01T00:00:00Z"));
    let on = || {
        let encryption = state().conversations.remove(0).encryption;
        View::Toggled("dm".into(), encryption)
    };
    let direct = |scene: &ChatScene| scene.voice.as_ref().unwrap().direct().is_some();
    let calling = || {
        let mut scene = dm(1280, 720, with("requested", Some("maja"), None));
        press(&mut scene, |b| *b == Button::Call);
        scene.voice_update(Update::Connected(1));
        assert!(direct(&scene) && says_encrypted(&scene) == [false; 2]);
        scene
    };
    // Accepted, with no key for the call to follow with: it goes on, plain,
    // and nothing calls it encrypted.
    let mut scene = calling();
    scene.social_result(on());
    assert!(direct(&scene) && !scene.voice.as_ref().unwrap().encrypted());
    assert_eq!(says_encrypted(&scene), [false; 2]);
    paint(&scene);
    // With one, both say so from the call's own word on, whichever of the
    // two connections was told first.
    scene.voice_update(Update::Encrypted(1));
    assert_eq!(says_encrypted(&scene), [true; 2]);
    paint(&scene);
    let mut early = calling();
    early.voice_update(Update::Encrypted(1));
    assert_eq!(says_encrypted(&early), [true, false]);
    early.social_result(on());
    assert!(direct(&early));
    assert_eq!(says_encrypted(&early), [true; 2]);
    // Switched off, it goes on under its keys: the call still says
    // encrypted, and the conversation no longer does. Learned from the lists
    // after an outage, that is the same, and so is switching it on again.
    for (mut scene, outage) in [(scene, false), (early, true)] {
        let off = || held("off", None);
        if outage {
            scene.social_result(View::Back(off()));
        } else {
            scene.social_result(View::Toggled("dm".into(), None));
            scene.social_result(View::Sync(off()));
        }
        assert!(direct(&scene) && scene.voice.as_ref().unwrap().encrypted());
        assert_eq!(says_encrypted(&scene), [true, false]);
        paint(&scene);
        // Whether to go on writing here without it is asked meanwhile too.
        assert!(!scene.social.current().unwrap().plain());
        press(&mut scene, |b| *b == Button::Chat);
        press(&mut scene, |b| *b == Button::Disable);
        assert!(scene.social.friends.ask.is_some());
        if outage {
            scene.social_result(View::Back(state()));
        } else {
            scene.social_result(on());
        }
        assert!(direct(&scene) && says_encrypted(&scene) == [true; 2]);
        // What protects it changed, and not its switch: that ends it.
        let encryption = state().conversations.remove(0).encryption;
        scene.social_result(View::Changed("dm".into(), encryption));
        assert!(!direct(&scene));
    }
}

/// A call in `dm` whose link was lost for good, in a conversation that
/// stands as `list` by then, with no key kept on this device.
fn lost(encrypted: bool, list: State) -> ChatScene {
    use stellarr_client::voice::Update;
    let mut scene = dm(1280, 720, list);
    (scene.social.kept, scene.social.keyless) = (None, true);
    let voice = scene.voice.as_mut().unwrap();
    voice.call("dm", "Maja Nowak", "maja", encrypted);
    scene.voice_update(Update::Failed(1, "Połączenie głosowe zostało zakończone."));
    assert!(scene.voice.as_ref().unwrap().current.is_none());
    scene
}
/// Presses the notice's button where a reader finds it.
fn reconnect(scene: &mut ChatScene) {
    let tree = crate::accessibility::Snapshot::new(1., None, Some(scene));
    let named = |i: &&crate::accessibility::Item| i.node.label() == Some(web!("room.reconnect"));
    let button = tree.items.iter().find(named).expect("a way back");
    let b = button.node.bounds().unwrap();
    click(scene, Rect::new(b.x0 as i32, b.y0 as i32, 20, 20));
}
/// The call this device is in, and whether it is encrypted.
fn in_call(scene: &ChatScene) -> Option<(&str, bool)> {
    let voice = scene.voice.as_ref().unwrap();
    voice.direct().map(|id| (id, voice.encrypted()))
}

#[test]
fn reconnecting_a_lost_plain_call_takes_the_keys_of_a_chat_encrypted_meanwhile() {
    // Open here: at once.
    let mut open = lost(false, friends());
    open.social_result(View::Unlocked("dm".into(), page(true)));
    open.take_action();
    reconnect(&mut open);
    assert_eq!(in_call(&open), Some(("dm", true)));
    // Locked: the header's way to the keys, here or from another room, and
    // the notice stays until they are there.
    for elsewhere in [false, true] {
        let mut scene = lost(false, friends());
        if elsewhere {
            scene.leave_direct();
            reconnect(&mut scene);
            assert!(in_call(&scene).is_none());
            assert!(matches!(
                scene.take_action(),
                Some(Action::Social(Op::Read(id, None))) if id == "dm"
            ));
            scene.social.keyless = true;
            scene.social_result(View::Conversation(friends(), "dm".into(), page(false)));
        } else {
            reconnect(&mut scene);
        }
        assert!(matches!(scene.social.security, Some(Security::Unlock)));
        assert!(in_call(&scene).is_none());
        assert!(scene.voice.as_ref().unwrap().problem.is_some());
        scene.take_action();
        scene.social_result(View::Unlocked("dm".into(), page(true)));
        assert_eq!(in_call(&scene), Some(("dm", true)));
        assert!(scene.voice.as_ref().unwrap().problem.is_none());
    }
}

#[test]
fn reconnecting_a_lost_encrypted_call_starts_plain_only_once_that_was_agreed_to() {
    for elsewhere in [false, true] {
        let mut scene = lost(true, held("off", None));
        if elsewhere {
            scene.leave_direct();
        }
        reconnect(&mut scene);
        if elsewhere {
            scene.take_action();
            let list = held("off", None);
            scene.social_result(View::Conversation(list, "dm".into(), page(false)));
        }
        assert!(in_call(&scene).is_none());
        assert_eq!(scene.call_refused(), Some(room::unsettled()));
        paint(&scene);
        let agreed = with("off", None, None);
        scene.social_result(View::Conversation(agreed, "dm".into(), page(false)));
        assert!(scene.call_refused().is_none());
        reconnect(&mut scene);
        assert_eq!(in_call(&scene), Some(("dm", false)));
    }
}

#[test]
fn reconnecting_a_call_that_stands_repairs_it_as_it_is() {
    use stellarr_client::voice::Update;
    let standing = |encrypted: bool, list: State| {
        let mut scene = lost(encrypted, list);
        let voice = scene.voice.as_mut().unwrap();
        voice.call("dm", "Maja Nowak", "maja", encrypted);
        scene.voice_update(Update::Connected(3));
        scene.voice_update(Update::MediaLost(3));
        assert!(scene.voice.as_ref().unwrap().media_lost());
        scene
    };
    // Encrypted or plain, whatever the conversation says by then: only a call
    // that is begun anew decides how it is protected.
    for encrypted in [true, false] {
        for list in [held("off", None), with("off", None, None), friends()] {
            let mut scene = standing(encrypted, list);
            scene.voice.as_mut().unwrap().mute();
            reconnect(&mut scene);
            assert_eq!(in_call(&scene), Some(("dm", encrypted)));
            assert!(scene.social.security.is_none() && scene.call_refused().is_none());
            let v = scene.voice.as_ref().unwrap();
            assert!(v.muted && !v.media_lost());
            // It is the same call: what the task says of it still counts.
            scene.voice_update(Update::MediaLost(3));
            assert!(scene.voice.as_ref().unwrap().media_lost());
        }
    }
}

#[test]
fn composer_note_asks_once_before_a_once_encrypted_chat_goes_on_in_the_clear() {
    for (state, by) in [("off", None), ("requested", Some("maja"))] {
        let mut scene = dm(960, 640, held(state, by));
        let (text, action) = scene.composer_off().unwrap();
        assert!(text.is_empty());
        assert!(matches!(action, Some((_, t)) if t == web!("e2ee.composer.allowPlaintext")));
        paint(&scene);
        press(&mut scene, |b| *b == Button::Disable);
        let asked = scene.social.friends.ask.as_ref();
        assert!(matches!(asked.unwrap().deed, Op::Disable(..)));
        assert!(scene.take_action().is_none());
    }
    // An own request goes back first, without a question.
    let mut mine = dm(960, 640, held("requested", Some("leon")));
    press(&mut mine, |b| *b == Button::Disable);
    assert!(mine.social.friends.ask.is_none());
    assert!(matches!(
        mine.take_action(),
        Some(Action::Social(Op::Disable(..)))
    ));
    assert!(
        dm(960, 640, with("off", None, None))
            .composer_off()
            .is_none()
    );
}

#[test]
fn the_header_keeps_its_pills_while_they_ring_and_in_another_call() {
    let mut scene = dm(1280, 720, with("off", None, None));
    let pills = |scene: &ChatScene| {
        let mut out: Vec<_> = scene
            .social_layer()
            .into_iter()
            .filter(|(b, r, _)| r.y < room::HEAD && r.x > 400 && *b != Button::Who)
            .collect();
        out.sort_by_key(|(_, r, _)| r.x);
        out
    };
    let quiet = pills(&scene);
    assert!(quiet[0].0 == Button::Call && quiet[1].0 == Button::Camera);
    assert!(quiet[2].0 == room::BELL && quiet.len() == 4);
    scene
        .social
        .ringing
        .insert("dm".into(), (0, Some("maja".into())));
    assert!(scene.banner().is_some() && pills(&scene) == quiet);
    paint(&scene);
    // Another call goes on: the pills are there, and calling leaves it.
    scene
        .voice
        .as_mut()
        .unwrap()
        .call("other", "Ola", "ola", false);
    assert!(pills(&scene) == quiet);
    press(&mut scene, |b| *b == Button::Call);
    assert_eq!(scene.voice.as_ref().unwrap().direct(), Some("dm"));
    assert!(scene.banner().is_none(), "answered from the header");
}

#[test]
fn a_call_from_a_locked_chat_unlocks_it_first() {
    let mut scene = dm(1280, 720, friends());
    scene.social.kept = None;
    scene.social.keyless = true;
    scene.take_action();
    press(&mut scene, |b| *b == Button::Call);
    assert!(matches!(scene.social.security, Some(Security::Unlock)));
    assert!(scene.voice.as_ref().unwrap().current.is_none());
    // A mistyped code keeps the call waiting; the right one starts it.
    scene.take_action();
    scene.social_result(View::Error(stellarr_client::encryption::WRONG_CODE));
    scene.take_action();
    scene.social_result(View::Unlocked("dm".into(), page(true)));
    let voice = scene.voice.as_ref().unwrap();
    assert!(voice.direct() == Some("dm") && voice.encrypted());
    // Closing the card forgets the call.
    let mut scene = dm(1280, 720, friends());
    scene.social.kept = None;
    scene.social.keyless = true;
    scene.take_action();
    press(&mut scene, |b| *b == Button::Camera);
    scene.take_action();
    press(&mut scene, |b| *b == Button::Back);
    scene.social_result(View::Unlocked("dm".into(), page(true)));
    assert!(scene.voice.as_ref().unwrap().current.is_none());
}

/// `.view`: the room comes in from Friends, and stays where it is from one
/// conversation to the next.
#[test]
fn a_conversation_comes_in_from_friends_and_not_from_another() {
    use stellarr_ui::motion::{Reduce, STANDARD};
    let mut scene = home(1280, 720);
    let mut s = Surface::recorder(1280, 720);
    // Half way through its 200 ms.
    let mut comes = |scene: &ChatScene, now| {
        for now in [now, now + 100] {
            s.frame(now, Reduce::Off);
            s.reset();
            scene.draw(&mut s);
        }
        let mut groups = s.layers().iter();
        groups.any(|l| (l.opacity - STANDARD.at(0.5)).abs() < 0.001)
    };
    comes(&scene, 1000);
    assert!(!comes(&scene, 2000));
    for (now, id, expected) in [(3000, "dm", true), (4000, "dm1", false)] {
        scene.social_result(View::Conversation(friends(), id.into(), page(false)));
        assert!(scene.social.current().is_some_and(|c| c.id == id));
        assert_eq!(comes(&scene, now), expected, "{id}");
        assert!(!comes(&scene, now + 500));
    }
}

/// The controls of a conversation that the kit does not paint change in the
/// 90 ms the web's take, and are at rest when those are over.
#[test]
fn what_the_pointer_is_on_changes_in_the_webs_time() {
    use stellarr_ui::motion::{Pose, Reduce};
    let refused = || {
        let mut scene = dm(1440, 800, held("requested", Some("leon")));
        press(&mut scene, |b| *b == Button::Refused("camera"));
        scene
    };
    let open = || dm(1440, 800, plain(friends()));
    let cases: [(ChatScene, Button); 4] = [
        (open(), Button::Call),
        (open(), Button::HideProfile),
        (open(), Button::Ask(Op::Block("maja".into()))),
        (refused(), Button::CloseNotice),
    ];
    for (i, (mut scene, b)) in cases.into_iter().enumerate() {
        scene.steady_caret();
        scene.event(Event::Leave, 0);
        let mut s = Surface::recorder(1440, 800);
        let mut moves = |scene: &ChatScene, now| {
            s.frame(now, Reduce::Off);
            s.reset();
            scene.draw_social(&mut s, Pose::REST);
            s.next_frame() == Some(now)
        };
        moves(&scene, 1000);
        assert!(!moves(&scene, 2000), "{i}");
        let r = at(&scene, |c| *c == b).unwrap();
        scene.event(Event::Move(r.x + 4, r.y + 4), 0);
        let on_its_way = [3000, 3045, 3090].map(|now| moves(&scene, now));
        assert_eq!(on_its_way, [true, true, false], "{i}");
        if b == Button::CloseNotice {
            // It sinks onto its edge in 100.
            scene.event(Event::Down, 0);
            let on_its_way = [4000, 4095, 4100].map(|now| moves(&scene, now));
            assert_eq!(on_its_way, [true, true, false]);
        }
    }
}

#[test]
fn a_call_that_cannot_be_made_says_why_under_the_header() {
    for (w, h) in [(320, 640), (621, 640), (1280, 720)] {
        // Encrypted before, and not agreed to go on without it.
        let mut scene = dm(w, h, held("requested", Some("leon")));
        assert!(!has(&scene, |b| matches!(b, Button::Call | Button::Camera)));
        press(&mut scene, |b| *b == Button::Refused("camera"));
        assert!(scene.take_action().is_none());
        assert!(scene.voice.as_ref().unwrap().current.is_none());
        let (card, close) = scene.refusal_layout().expect("reason shown");
        assert!(card.y >= room::HEAD && close.x + close.width as i32 <= w as i32);
        assert!(scene.call_refused().unwrap().contains("szyfrowania"));
        paint(&scene);
        // It stands in the flow: the history starts under it.
        let rows = |scene: &ChatScene| scene.private_front().unwrap().view.y;
        assert_eq!(rows(&scene), card.y + card.height as i32);
        press(&mut scene, |b| *b == Button::CloseNotice);
        assert!(scene.refusal_layout().is_none());
        assert_eq!(rows(&scene), room::HEAD);
        // A code said to differ lets no call start either, and says so.
        let mut scene = dm(w, h, friends());
        scene
            .social
            .standing
            .insert("maja".into(), Verification::Differs);
        press(&mut scene, |b| *b == Button::Call);
        assert!(scene.refusal_layout().is_some());
        assert!(scene.voice.as_ref().unwrap().current.is_none());
        scene.social.standing.clear();
        scene.social_result(View::Unlocked("dm".into(), page(true)));
        assert!(scene.refusal_layout().is_none());
    }
}

#[test]
fn on_a_phone_the_name_opens_the_profile_and_the_topic_gives_way() {
    let has_button = |w: u32| {
        let scene = dm(w, 720, with("off", None, None));
        has(&scene, |b| matches!(b, Button::Profile(_)))
    };
    assert!(!has_button(360) && !has_button(767));
    assert!(has_button(768) && has_button(1024));
}

#[test]
fn the_camera_pill_calls_with_the_camera_on_and_turns_it_off() {
    let mut scene = dm(1280, 720, with("off", None, None));
    press(&mut scene, |b| *b == Button::Camera);
    assert_eq!(scene.voice.as_ref().unwrap().direct(), Some("dm"));
    assert!(scene.stage_panel(), "the call has the room while it rings");
    for generation in 0..8 {
        scene.voice_update(stellarr_client::voice::Update::Connected(generation));
    }
    let on = |scene: &ChatScene| {
        let v = scene.voice.as_ref().unwrap();
        assert!(v.connected);
        v.camera()
    };
    assert!(on(&scene) && scene.stage_panel());
    // In the call the pills stay, the call one pressed.
    assert!(scene.in_this_call() && has(&scene, |b| *b == Button::Call));
    paint(&scene);
    for now in [false, true] {
        press(&mut scene, |b| *b == Button::Camera);
        assert_eq!(on(&scene), now);
    }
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
                    scene.focus_on(Button::Input);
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
                "search" => {
                    scene.focus_on(Button::Input);
                    scene.event(Event::Text("zzz".into()), 0);
                }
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
                            scene.social.security = Some(Security::Unlock);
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

/// As on the web, only a block takes the conversation of the two away.
#[test]
fn a_friendship_changed_in_a_conversation_leaves_it_open() {
    // From the profile beside it, or from the person's card and menu.
    for card in [false, true] {
        for op in [Op::Remove("maja".into()), Op::Block("maja".into())] {
            let mut scene = home(1280, 720);
            let open = View::Conversation(plain(friends()), "dm".into(), page(false));
            scene.social_result(open);
            scene.take_action();
            scene.social.field.body = "szkic".into();
            if card {
                scene.quiet_relation(op.clone())
            } else {
                scene.send_private(op.clone())
            }
            assert_eq!(scene.take_action(), Some(Action::Social(op.clone())));
            let blocked = matches!(op, Op::Block(_));
            let mut list = plain(friends());
            list.friends.retain(|f| f.user.id != "maja");
            if blocked {
                list.conversations.clear();
            }
            scene.social_result(View::List(list));
            let p = &scene.social;
            assert_eq!(p.conversation.is_none(), blocked, "{op:?}");
            assert_eq!(p.field.body, if blocked { "" } else { "szkic" });
            assert!(!p.pending && p.notice.is_empty() && p.list.friends.len() == 6);
        }
    }
    // The way back to the lists still leads there.
    let mut scene = home(1280, 720);
    let open = View::Conversation(plain(friends()), "dm".into(), page(false));
    scene.social_result(open);
    scene.take_action();
    scene.send_private(Op::Refresh);
    scene.social_result(View::List(plain(friends())));
    assert!(scene.social.conversation.is_none());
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
    // One that went out says nothing, and the red strip goes.
    scene.shell.relation = Some(Op::Invite("nowy".into()));
    scene.social_result(View::Invited("nowy".into(), Invite::Sent, friends()));
    assert!(scene.live.as_ref().unwrap().notice.is_empty());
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
    // What is written on the open conversation's own card goes at once.
    scene.event(Event::Text("hej".into()), 0);
    scene.event(Event::Key(Key::Enter), 0);
    assert!(matches!(
        scene.take_action(),
        Some(Action::Social(Op::Send { peer, text, .. })) if peer == "maja" && text == "hej"
    ));
    assert!(scene.shell.card.is_none());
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
